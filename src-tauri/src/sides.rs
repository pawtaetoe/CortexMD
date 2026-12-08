// The Local and Server sides (docs/02 §4) and each open space (docs/06 §1): each its own
// vault on its own thread, with its own writer, index, history and Bin. The webview names a
// Server page by its path with `server:` in front, a page in a space with `space:<slug>:`,
// and a Local page by its plain path, so with no server everything reads as before. `:` is
// never in a vault path, so a prefix can't be taken for a folder.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock, mpsc};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use vault_core::{Actor, Moved, RevHash, Vault, VaultError, VaultGone, VaultPath, VaultService};

pub const SERVER_PREFIX: &str = "server:";
pub const SPACE_PREFIX: &str = "space:";
// A space's slug: kebab case, as the server makes it from the space's name.
const MAX_SLUG_LEN: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    #[default]
    Local,
    Server,
    // An open space, by its slug.
    Space(String),
}

// Whether `slug` can name a space: lower-case letters, digits and single hyphens, so it is
// safe as a folder name and in a path prefix.
pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= MAX_SLUG_LEN
        && !slug.starts_with('-')
        && !slug.ends_with('-')
        && !slug.contains("--")
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

impl Side {
    // The side a webview path names, and the vault path on it. A malformed space prefix
    // reads as a Local path, which then fails as no vault path holds a colon.
    pub fn of(path: &str) -> (Side, &str) {
        if let Some(rest) = path.strip_prefix(SERVER_PREFIX) {
            return (Side::Server, rest);
        }
        if let Some((slug, rest)) = path
            .strip_prefix(SPACE_PREFIX)
            .and_then(|named| named.split_once(':'))
            .filter(|(slug, _)| valid_slug(slug))
        {
            return (Side::Space(slug.to_owned()), rest);
        }
        (Side::Local, path)
    }

    // `path` on this side as the webview names it.
    pub fn qualify(&self, path: &str) -> String {
        match self {
            Side::Local => path.to_owned(),
            Side::Server => format!("{SERVER_PREFIX}{path}"),
            Side::Space(slug) => format!("{SPACE_PREFIX}{slug}:{path}"),
        }
    }

    pub fn is_space(&self) -> bool {
        matches!(self, Side::Space(_))
    }
}

// Commands take a side as `"local"`, `"server"` or `"space:<slug>"`.
impl fmt::Display for Side {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Side::Local => out.write_str("local"),
            Side::Server => out.write_str("server"),
            Side::Space(slug) => write!(out, "{SPACE_PREFIX}{slug}"),
        }
    }
}

impl Serialize for Side {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Side {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        match text.as_str() {
            "local" => Ok(Side::Local),
            "server" => Ok(Side::Server),
            named => named
                .strip_prefix(SPACE_PREFIX)
                .filter(|slug| valid_slug(slug))
                .map(|slug| Side::Space(slug.to_owned()))
                .ok_or_else(|| serde::de::Error::custom("not a side")),
        }
    }
}

// An open space's vault, and whether this device may write to it: not as a viewer, nor in
// an archived space, whoever owns it (docs/06 §2).
pub struct SpaceRoot {
    pub service: VaultService,
    pub writable: Arc<AtomicBool>,
}

impl SpaceRoot {
    pub fn writable(&self) -> bool {
        self.writable.load(Ordering::Relaxed)
    }
}

// The open spaces by slug, opened and closed by `spaces::SpaceManager`.
#[derive(Default)]
pub struct SpaceRoots(RwLock<BTreeMap<String, Arc<SpaceRoot>>>);

impl SpaceRoots {
    pub fn get(&self, slug: &str) -> Option<Arc<SpaceRoot>> {
        self.read().get(slug).cloned()
    }

    pub fn insert(&self, slug: String, root: Arc<SpaceRoot>) {
        self.0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(slug, root);
    }

    pub fn remove(&self, slug: &str) -> Option<Arc<SpaceRoot>> {
        self.0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(slug)
    }

    // Every open space, by slug.
    pub fn all(&self) -> Vec<(String, Arc<SpaceRoot>)> {
        let open = self.read();
        open.iter()
            .map(|(slug, root)| (slug.clone(), Arc::clone(root)))
            .collect()
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, BTreeMap<String, Arc<SpaceRoot>>> {
        self.0
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

// One side's vault thread, borrowed from `Sides` or held with its open space.
pub enum SideVault<'a> {
    Own(&'a VaultService),
    Space(Arc<SpaceRoot>),
}

impl Deref for SideVault<'_> {
    type Target = VaultService;

    fn deref(&self) -> &VaultService {
        match self {
            SideVault::Own(service) => service,
            SideVault::Space(root) => &root.service,
        }
    }
}

// A write to a space this device may only read, refused before it reaches the vault.
#[derive(Debug, PartialEq, Eq)]
pub struct ReadOnlySpace;

pub struct Sides {
    pub local: VaultService,
    // Empty until a server is paired, and again once it is turned off.
    pub server: VaultService,
    pub spaces: Arc<SpaceRoots>,
    // Answers for a space that isn't open: no vault, as for a closed Server side.
    closed: VaultService,
    // Held while a page moves across, so two moves never wait on each other's threads.
    across: tokio::sync::Mutex<()>,
}

impl Sides {
    pub fn new(local: VaultService, server: VaultService) -> std::io::Result<Self> {
        Ok(Self {
            local,
            server,
            spaces: Arc::default(),
            closed: VaultService::start(None)?,
            across: tokio::sync::Mutex::new(()),
        })
    }

    pub fn get(&self, side: &Side) -> SideVault<'_> {
        match side {
            Side::Local => SideVault::Own(&self.local),
            Side::Server => SideVault::Own(&self.server),
            Side::Space(slug) => match self.spaces.get(slug) {
                Some(root) => SideVault::Space(root),
                None => SideVault::Own(&self.closed),
            },
        }
    }

    // As `get`, for a write: refused for a space this device may only read.
    pub fn writing(&self, side: &Side) -> Result<SideVault<'_>, ReadOnlySpace> {
        match self.get(side) {
            SideVault::Space(root) if !root.writable() => Err(ReadOnlySpace),
            vault => Ok(vault),
        }
    }

    // Every side with a vault to ask: Local, Server, then each open space by slug. A side
    // that isn't open answers with no vault.
    pub fn all(&self) -> Vec<(Side, SideVault<'_>)> {
        let mut sides = vec![
            (Side::Local, SideVault::Own(&self.local)),
            (Side::Server, SideVault::Own(&self.server)),
        ];
        sides.extend(
            self.spaces
                .all()
                .into_iter()
                .map(|(slug, root)| (Side::Space(slug), SideVault::Space(root))),
        );
        sides
    }

    // Whether the Server side's vault is open.
    pub async fn server_open(&self) -> bool {
        self.server
            .with_slot(|open| open.is_some())
            .await
            .unwrap_or(false)
    }

    // Where pages made without a place go (captures, Today, New from template): the Server
    // side while it is open, where they sync, else Local.
    pub async fn creating_side(&self) -> Side {
        if self.server_open().await {
            Side::Server
        } else {
            Side::Local
        }
    }

    // Moves the page at `path` on `from`, still at `expected`, into `to` inside `parent`
    // (None: its top level), with `Vault::move_across`.
    pub async fn move_across(
        &self,
        (from, to): (&Side, &Side),
        path: VaultPath,
        expected: RevHash,
        parent: Option<VaultPath>,
        actor: Actor,
    ) -> Result<Result<Vec<Moved>, VaultError>, VaultGone> {
        let _across = self.across.lock().await;
        if from == to {
            return Err(VaultGone);
        }
        let (source, target) = (self.get(from), self.get(to));
        move_between(&source, &target, path, expected, parent, actor).await
    }

    // As `move_across`, from a vault of no side (a space's copy being moved back) into `to`.
    pub async fn move_in(
        &self,
        source: &VaultService,
        to: &Side,
        path: VaultPath,
        expected: RevHash,
        actor: Actor,
    ) -> Result<Result<Vec<Moved>, VaultError>, VaultGone> {
        let _across = self.across.lock().await;
        move_between(source, &self.get(to), path, expected, None, actor).await
    }
}

// Moves the page at `path` in `source`, still at `expected`, into `target` inside `parent`,
// with `Vault::move_across`. The target's vault is lent to the source's thread for the move,
// its own queue waiting meanwhile. The two must be different threads.
async fn move_between(
    source: &VaultService,
    target: &VaultService,
    path: VaultPath,
    expected: RevHash,
    parent: Option<VaultPath>,
    actor: Actor,
) -> Result<Result<Vec<Moved>, VaultError>, VaultGone> {
    let (lend, lent) = mpsc::channel::<Option<Vault>>();
    let (give_back, returned) = mpsc::channel::<Vault>();
    let lending = target.with_slot(move |slot| match lend.send(slot.take()) {
        // The source's thread stopped before taking it: it stays here.
        Err(mpsc::SendError(vault)) => *slot = vault,
        Ok(()) => *slot = returned.recv().ok(),
    });
    let moving = source.with_slot(move |open| {
        let mut target = lent.recv().ok().flatten();
        let moved = match (open.as_mut(), target.as_mut()) {
            (Some(source), Some(target)) => {
                Some(source.move_across(&path, &expected, target, parent.as_ref(), &actor))
            }
            _ => None,
        };
        if let Some(target) = target {
            let _ = give_back.send(target);
        }
        moved
    });
    let (lent, moved) = tokio::join!(lending, moving);
    lent?;
    moved?.ok_or(VaultGone)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use vault_core::ActorKind;

    #[test]
    fn a_path_names_its_side() {
        assert_eq!(Side::of("plan.md"), (Side::Local, "plan.md"));
        assert_eq!(Side::of("server:a/b.md"), (Side::Server, "a/b.md"));
        assert_eq!(Side::Server.qualify("a/b.md"), "server:a/b.md");
        assert_eq!(Side::Local.qualify("a/b.md"), "a/b.md");
        // No vault path holds a colon, so no Local page can look like a Server one.
        assert!(VaultPath::parse("server:a.md").is_err());
    }

    #[test]
    fn a_space_path_names_its_space() {
        let team = Side::Space("team-alpha".to_owned());
        assert_eq!(
            Side::of("space:team-alpha:a/b.md"),
            (team.clone(), "a/b.md")
        );
        assert_eq!(team.qualify("a/b.md"), "space:team-alpha:a/b.md");
        // A slug that can't be one leaves a path no vault takes.
        for odd in [
            "space:Team:a.md",
            "space::a.md",
            "space:a.md",
            "space:../x:a.md",
        ] {
            let (side, rest) = Side::of(odd);
            assert_eq!(side, Side::Local, "{odd}");
            assert!(VaultPath::parse(rest).is_err(), "{odd}");
        }
    }

    #[test]
    fn only_kebab_case_names_a_space() {
        for good in ["a", "team-alpha", "q3-2", "x9"] {
            assert!(valid_slug(good), "{good}");
        }
        let long = "a".repeat(MAX_SLUG_LEN + 1);
        for bad in [
            "",
            "-a",
            "a-",
            "a--b",
            "A",
            "a_b",
            "a/b",
            "..",
            "a b",
            long.as_str(),
        ] {
            assert!(!valid_slug(bad), "{bad}");
        }
    }

    #[test]
    fn commands_name_a_side_in_words() {
        let side = |text: &str| serde_json::from_value::<Side>(serde_json::json!(text));
        assert_eq!(side("local").unwrap(), Side::Local);
        assert_eq!(side("server").unwrap(), Side::Server);
        assert_eq!(side("space:team").unwrap(), Side::Space("team".to_owned()));
        assert!(side("space:").is_err());
        assert!(side("space:Team").is_err());
        assert!(side("Server").is_err());
        let named = serde_json::to_value(Side::Space("team".to_owned())).unwrap();
        assert_eq!(named, "space:team");
        assert_eq!(serde_json::to_value(Side::Local).unwrap(), "local");
    }

    pub(crate) fn opened(dir: &tempfile::TempDir, name: &str) -> VaultService {
        let root = dir.path().join(name);
        std::fs::create_dir(&root).unwrap();
        let cache = dir.path().join(format!("{name}-cache"));
        VaultService::start(Some(Vault::open(&root, &cache).unwrap())).unwrap()
    }

    pub(crate) fn space(service: VaultService, writable: bool) -> Arc<SpaceRoot> {
        Arc::new(SpaceRoot {
            service,
            writable: Arc::new(AtomicBool::new(writable)),
        })
    }

    fn me() -> Actor {
        Actor::new("local", ActorKind::Human)
    }

    async fn put(service: &VaultService, path: &str) -> RevHash {
        let path = VaultPath::parse(path).unwrap();
        service
            .run(move |vault| vault.save(&path, b"Text\n", None, &me()))
            .await
            .unwrap()
            .unwrap()
    }

    async fn listed(service: &VaultService) -> Vec<String> {
        let notes = service.run(|vault| vault.notes()).await.unwrap().unwrap();
        notes.into_iter().map(|note| note.path).collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn each_side_answers_for_its_own_vault() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), VaultService::start(None).unwrap()).unwrap();
        assert!(!sides.server_open().await);
        put(&sides.get(&Side::Local), "plan.md").await;
        assert!(sides.get(&Side::Server).run(|_| ()).await.is_err());

        let sides = Sides::new(opened(&dir, "local2"), opened(&dir, "server")).unwrap();
        assert!(sides.server_open().await);
        put(&sides.get(&Side::Server), "trip.md").await;
        assert!(listed(&sides.get(&Side::Local)).await.is_empty());
        assert_eq!(listed(&sides.get(&Side::Server)).await, ["trip.md"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_space_answers_while_open_and_refuses_writes_while_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), opened(&dir, "server")).unwrap();
        let team = Side::Space("team".to_owned());
        assert!(sides.get(&team).run(|_| ()).await.is_err());

        sides
            .spaces
            .insert("team".to_owned(), space(opened(&dir, "team"), true));
        put(&sides.writing(&team).unwrap(), "notes.md").await;
        assert_eq!(listed(&sides.get(&team)).await, ["notes.md"]);
        let named: Vec<Side> = sides.all().into_iter().map(|(side, _)| side).collect();
        assert_eq!(named, [Side::Local, Side::Server, team.clone()]);

        sides
            .spaces
            .get("team")
            .unwrap()
            .writable
            .store(false, Ordering::Relaxed);
        assert!(matches!(sides.writing(&team), Err(ReadOnlySpace)));
        // Reading goes on.
        assert_eq!(listed(&sides.get(&team)).await, ["notes.md"]);
        // Local and Server are never read-only here.
        assert!(sides.writing(&Side::Server).is_ok());

        sides.spaces.remove("team");
        assert!(sides.get(&team).run(|_| ()).await.is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_page_moves_across_and_both_sides_stay_open() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), opened(&dir, "server")).unwrap();
        let rev = put(&sides.local, "plan.md").await;
        let path = VaultPath::parse("plan.md").unwrap();
        let moves = sides
            .move_across((&Side::Local, &Side::Server), path, rev, None, me())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(moves[0].to.as_str(), "plan.md");
        assert!(listed(&sides.local).await.is_empty());
        assert_eq!(listed(&sides.server).await, ["plan.md"]);
        // And back, the lent vault in place again on each thread.
        let rev = sides
            .server
            .run(|vault| vault.read(&VaultPath::parse("plan.md").unwrap()))
            .await
            .unwrap()
            .unwrap()
            .1;
        let path = VaultPath::parse("plan.md").unwrap();
        sides
            .move_across((&Side::Server, &Side::Local), path, rev, None, me())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(listed(&sides.local).await, ["plan.md"]);
        assert!(listed(&sides.server).await.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_page_moves_from_the_server_side_into_a_space() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), opened(&dir, "server")).unwrap();
        sides
            .spaces
            .insert("team".to_owned(), space(opened(&dir, "team"), true));
        let rev = put(&sides.server, "plan.md").await;
        let team = Side::Space("team".to_owned());
        let path = VaultPath::parse("plan.md").unwrap();
        sides
            .move_across((&Side::Server, &team), path, rev, None, me())
            .await
            .unwrap()
            .unwrap();
        assert!(listed(&sides.server).await.is_empty());
        assert_eq!(listed(&sides.get(&team)).await, ["plan.md"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_no_server_vault_nothing_moves() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), VaultService::start(None).unwrap()).unwrap();
        let rev = put(&sides.local, "plan.md").await;
        let path = VaultPath::parse("plan.md").unwrap();
        let moved = sides
            .move_across((&Side::Local, &Side::Server), path, rev, None, me())
            .await;
        assert!(moved.is_err());
        assert_eq!(listed(&sides.local).await, ["plan.md"]);
    }
}
