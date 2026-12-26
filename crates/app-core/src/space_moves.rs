// Make into a space… and Move back to personal (docs/06 §6): pages cross between the
// Server side and a space by copy-then-delete, as two vaults share no transaction. An
// interruption can leave a duplicate but never a loss, and running it again for the same
// page or space picks up where it stopped, kept in `space-move.json` until it finishes.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use vault_core::{ErrorCode, Moved, RevHash, Vault, VaultError, VaultPath, VaultService};

use crate::account_commands::{failed, segment};
use crate::commands::{CommandError, CommandResult, human, page_draft};
use crate::server_api::{ApiError, ServerApi};
use crate::server_link::Session;
use crate::sides::{Side, Sides};
use crate::space_commands::space_failed;
use crate::space_links::{Relink, relink};
use crate::space_sync::copy_synced;
use crate::spaces::{Space, SpaceManager};
use crate::sync_runner::{RunOutcome, Syncer};
use crate::vault_place::write_data;

const JOB_FILE: &str = "space-move.json";
// Where a space is copied to be moved back, in the app's data folder.
const COPIES_FOLDER: &str = "space-copies";
const MAKE_STEPS: usize = 4;
const BACK_STEPS: usize = 5;

// Held while a move runs, so two never share the job file.
static MOVING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

// A move under way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Job {
    // The Server page at `path` is becoming the space `slug`.
    Make { path: String, slug: String },
    // The space `slug` is moving back, under the Server page `page` once copied.
    Back { slug: String, page: Option<String> },
}

fn load_job(data_dir: &Path) -> Option<Job> {
    match fs::read_to_string(data_dir.join(JOB_FILE)) {
        // The parser's words aren't logged, as they can quote page names.
        Ok(text) => serde_json::from_str(&text)
            .map_err(|_| eprintln!("The unfinished move is damaged, so it is ignored."))
            .ok(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            eprintln!("Couldn't read the unfinished move, so it is ignored: {error}");
            None
        }
    }
}

fn keep_job(data_dir: &Path, job: &Job) -> CommandResult<()> {
    let text = serde_json::to_string(job).map_err(CommandError::internal)?;
    write_data(data_dir, JOB_FILE, &text).map_err(CommandError::internal)
}

fn end_job(data_dir: &Path) {
    match fs::remove_file(data_dir.join(JOB_FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            eprintln!("Couldn't clear the finished move: {error}");
        }
        _ => {}
    }
}

// A new space as the server makes it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Created {
    pub slug: String,
}

// `POST /api/v1/spaces { name }`; the caller is its owner.
pub async fn create_space(
    api: &ServerApi,
    session: &Session,
    name: &str,
) -> CommandResult<Created> {
    let body = serde_json::json!({ "name": name });
    api.post(session, "/api/v1/spaces", &body)
        .await
        .map_err(|error| match error {
            ApiError::Code(ErrorCode::PolicyDenied, None) => CommandError::new(
                ErrorCode::PolicyDenied,
                "Guests can’t make spaces. Ask the server’s admin to make you a full user.",
            ),
            other => space_failed(other),
        })
}

// How far a move has come, in steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

// What a move works with.
pub struct SpaceMoves<'a> {
    pub sides: &'a Sides,
    pub spaces: &'a Arc<SpaceManager>,
    pub personal: &'a Arc<Syncer>,
    pub api: &'a ServerApi,
    pub session: Session,
    pub data_dir: &'a Path,
    pub progress: &'a (dyn Fn(Progress) + Send + Sync),
}

impl SpaceMoves<'_> {
    fn step(&self, done: usize, total: usize) {
        (self.progress)(Progress { done, total });
    }

    // Makes the Server page at `path` (as the webview names it) and its sub-pages into a new
    // space named `name`: the space is made, the page copied into it, then sent to the Server
    // side's Bin. Returns the space.
    pub async fn make_space(&self, path: &str, name: &str) -> CommandResult<Space> {
        let page = match Side::of(path) {
            (Side::Server, page) => VaultPath::parse(page)?,
            _ => {
                return Err(CommandError::new(
                    ErrorCode::PathInvalid,
                    "Only pages under Server can be made into a space.",
                ));
            }
        };
        let _moving = MOVING.lock().await;
        self.step(0, MAKE_STEPS);
        let slug = match load_job(self.data_dir) {
            Some(Job::Make { path, slug }) if path == page.as_str() => slug,
            _ => {
                let created = create_space(self.api, &self.session, name).await?;
                let job = Job::Make {
                    path: page.as_str().to_owned(),
                    slug: created.slug.clone(),
                };
                keep_job(self.data_dir, &job)?;
                created.slug
            }
        };
        self.step(1, MAKE_STEPS);
        self.spaces.refresh().await.map_err(failed)?;
        let space = Side::Space(slug.clone());
        if self.sides.roots.get(&space).is_none() {
            return Err(CommandError::new(
                ErrorCode::Internal,
                "The new space didn’t open here. Try again; the page is still in your Server pages.",
            ));
        }
        self.step(2, MAKE_STEPS);
        let at = page.clone();
        let current = self.sides.server.run(move |vault| vault.read(&at)).await?;
        let moves = match current {
            Ok((_, rev)) => {
                self.sides
                    .move_across((&Side::Server, &space), page, rev, None, human())
                    .await??
            }
            // Moved on an earlier try, to the new space's top level under its own name.
            Err(VaultError::NotFound(_)) => vec![Moved {
                to: VaultPath::parse(page.as_str().rsplit('/').next().unwrap_or_default())?,
                from: page,
            }],
            Err(error) => return Err(error.into()),
        };
        relink(self.sides, &slug, Relink::Into(moves)).await;
        // Ended before the upload, which the space's sync retries by itself: a kept job would
        // send a later page of this name into this space.
        end_job(self.data_dir);
        self.step(3, MAKE_STEPS);
        if let Some(syncer) = self.spaces.syncer(&space) {
            syncer.sync_and_wait().await;
        }
        self.personal.request();
        self.step(4, MAKE_STEPS);
        self.spaces
            .space(&slug)
            .ok_or_else(|| CommandError::coded(ErrorCode::NotFound))
    }

    // Copies the space `slug` under a new Server page named after it, then archives the
    // space for its other members. Returns the new page as the webview names it.
    pub async fn space_to_personal(&self, slug: &str) -> CommandResult<String> {
        let space = self
            .spaces
            .space(slug)
            .ok_or_else(|| CommandError::coded(ErrorCode::NotFound))?;
        if !space.owned() {
            return Err(CommandError::new(
                ErrorCode::PolicyDenied,
                "Only the space’s owner can move it back to personal.",
            ));
        }
        let vault_id = self
            .spaces
            .vault_of(&Side::Space(slug.to_owned()))
            .ok_or_else(|| CommandError::coded(ErrorCode::NotFound))?;
        let _moving = MOVING.lock().await;
        self.step(0, BACK_STEPS);
        let copied = match load_job(self.data_dir) {
            Some(Job::Back {
                slug: was,
                page: Some(page),
            }) if was == slug => {
                let at = VaultPath::parse(&page)?;
                let there = self
                    .sides
                    .server
                    .run(move |vault| vault.read(&at).is_ok())
                    .await?;
                there.then_some(page)
            }
            _ => None,
        };
        let page = match copied {
            Some(page) => page,
            None => self.copy_back(slug, &space.name).await?,
        };
        let under = page.strip_suffix(".md").unwrap_or(&page).to_owned();
        relink(self.sides, slug, Relink::Back(under)).await;
        self.step(3, BACK_STEPS);
        // The space stays as it is until the copy is safe on the server.
        if self.personal.sync_and_wait().await != (RunOutcome::Synced { settled: true }) {
            return Err(CommandError::new(
                ErrorCode::ServerOffline,
                "The pages are in your Server pages, but haven’t reached the server yet, so the space was left as it is. Try again to finish.",
            ));
        }
        self.step(4, BACK_STEPS);
        let route = format!("/api/v1/vaults/{}/archive", segment(&vault_id));
        self.api
            .post_done(&self.session, &route)
            .await
            .map_err(space_failed)?;
        end_job(self.data_dir);
        self.spaces.refresh_soon();
        self.step(BACK_STEPS, BACK_STEPS);
        Ok(Side::Server.qualify(&page))
    }

    // The space's pages moved, on a copy of it, under one page titled `name`, which then
    // moves to the Server side's top level; the space itself is left as it is. Returns the
    // page's path there.
    async fn copy_back(&self, slug: &str, name: &str) -> CommandResult<String> {
        keep_job(
            self.data_dir,
            &Job::Back {
                slug: slug.to_owned(),
                page: None,
            },
        )?;
        let root = self
            .sides
            .get(&Side::Space(slug.to_owned()))
            .run(|vault| vault.root().to_path_buf())
            .await?;
        let copy = self.data_dir.join(COPIES_FOLDER).join(slug);
        let opening = copy.clone();
        let vault = tokio::task::spawn_blocking(move || open_copy_of(&root, &opening))
            .await
            .map_err(CommandError::internal)??;
        let service = VaultService::start(Some(vault)).map_err(CommandError::internal)?;
        self.step(1, BACK_STEPS);
        let draft = page_draft(name, None)?;
        let (top, rev) = service
            .run(move |vault| gather_under(vault, &draft))
            .await??;
        self.step(2, BACK_STEPS);
        let moved = self
            .sides
            .move_in(&service, &Side::Server, top, rev, human())
            .await??;
        let page = moved
            .first()
            .map(|moved| moved.to.as_str().to_owned())
            .ok_or_else(|| CommandError::coded(ErrorCode::NotFound))?;
        keep_job(
            self.data_dir,
            &Job::Back {
                slug: slug.to_owned(),
                page: Some(page.clone()),
            },
        )?;
        tokio::task::spawn_blocking(move || {
            drop(service);
            if let Err(error) = fs::remove_dir_all(&copy) {
                eprintln!("Couldn't clear the space's copy: {error}");
            }
        });
        Ok(page)
    }
}

// A fresh vault holding the synced files of the space at `root`, at `copy`.
fn open_copy_of(root: &Path, copy: &PathBuf) -> CommandResult<Vault> {
    match fs::remove_dir_all(copy) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(CommandError::internal(error));
        }
        _ => {}
    }
    copy_synced(root, copy).map_err(CommandError::internal)?;
    let cache = copy.with_extension("index");
    Ok(Vault::open(copy, &cache)?)
}

// Makes a top-level page from `draft` and moves every other top-level page inside it, links
// following; returns it with its rev.
fn gather_under(
    vault: &mut Vault,
    draft: &vault_core::NoteDraft,
) -> vault_core::Result<(VaultPath, RevHash)> {
    let (top, _) = vault.create_titled_note("", draft, &human())?;
    for note in vault.notes()? {
        let Ok(path) = VaultPath::parse(&note.path) else {
            continue;
        };
        if path == top || note.path.contains('/') {
            continue;
        }
        let rev = vault.read(&path)?.1;
        vault.move_page(&path, Some(&top), &rev, &human())?;
    }
    let rev = vault.read(&top)?.1;
    Ok((top, rev))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(text: &str) -> VaultPath {
        VaultPath::parse(text).unwrap()
    }

    #[test]
    fn a_space_gathers_under_one_page_with_its_links() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path(), &dir.path().join("cache")).unwrap();
        vault
            .save(&note("plan.md"), b"See [[notes]].\n", None, &human())
            .unwrap();
        vault
            .save(&note("notes.md"), b"Notes\n", None, &human())
            .unwrap();
        vault
            .save(&note("notes/deep.md"), b"Deep\n", None, &human())
            .unwrap();
        let draft = page_draft("Team", None).unwrap();
        let (top, _) = gather_under(&mut vault, &draft).unwrap();
        assert_eq!(top.as_str(), "team.md");
        let mut paths: Vec<String> = vault.notes().unwrap().into_iter().map(|n| n.path).collect();
        paths.sort();
        assert_eq!(
            paths,
            [
                "team.md",
                "team/notes.md",
                "team/notes/deep.md",
                "team/plan.md"
            ]
        );
        let plan = vault.read(&note("team/plan.md")).unwrap().0;
        assert_eq!(String::from_utf8(plan).unwrap(), "See [[team/notes]].\n");
    }

    #[test]
    fn a_damaged_job_is_no_job() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(JOB_FILE), "{\"kind\":").unwrap();
        assert_eq!(load_job(dir.path()), None);
    }

    #[test]
    fn an_unreadable_job_is_no_job() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the file should be can't be read as one.
        fs::create_dir(dir.path().join(JOB_FILE)).unwrap();
        assert_eq!(load_job(dir.path()), None);
    }

    #[test]
    fn a_job_is_kept_until_it_ends() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load_job(dir.path()), None);
        let job = Job::Make {
            path: "plan.md".to_owned(),
            slug: "plan".to_owned(),
        };
        keep_job(dir.path(), &job).unwrap();
        assert_eq!(load_job(dir.path()), Some(job));
        end_job(dir.path());
        assert_eq!(load_job(dir.path()), None);
    }
}
