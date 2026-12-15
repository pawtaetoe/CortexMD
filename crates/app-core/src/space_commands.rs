// Shared spaces (docs/06 §2, §6, §8; docs/agent/phase7-plan.md 7b): listing, managing and
// membership and linked repositories through the server's routes with this device's token,
// Make into a space… and Move back to personal, Recent changes, and presence.

use serde::{Deserialize, Serialize};
use vault_core::{ErrorCode, VaultPath};

use crate::App;
use crate::account_commands::{checked_name, failed, segment, session};
use crate::commands::{CommandError, CommandResult};
use crate::events::emit;
use crate::github_commands::parse_repo;
use crate::invitee::{Invite, SentInvite, person_body};
use crate::presence::PageEditors;
use crate::server_api::{ApiError, ServerApi};
use crate::server_commands::server_answers;
use crate::server_link::{ServerLink, Session};
use crate::sides::Side;
use crate::space_history::{ChangeVersions, change_versions};
use crate::space_moves::{Progress, SpaceMoves, create_space as create_on_server};
use crate::spaces::{AGENT_ACCESS, Member, Space, SpaceManager};

// The event the webview hears as Make into a space… or Move back to personal goes on.
const MAKE_SPACE_PROGRESS: &str = "make-space-progress";
const MEMBER_ROLES: [&str; 2] = ["editor", "viewer"];

const NOT_HERE: &str = "That space isn’t on this device anymore.";

// A failed space call in words for the user: the server's own, when it says which rule
// refused, else ours.
pub(crate) fn space_failed(error: ApiError) -> CommandError {
    match error {
        ApiError::Code(code @ (ErrorCode::PolicyDenied | ErrorCode::AlreadyExists), Some(said)) => {
            CommandError::new(code, said)
        }
        ApiError::Code(ErrorCode::PolicyDenied, _) => CommandError::new(
            ErrorCode::PolicyDenied,
            "Only the space’s owner can do that.",
        ),
        ApiError::Code(ErrorCode::NotFound, _) => CommandError::new(
            ErrorCode::NotFound,
            "That space or person isn’t there anymore. Close this and open it again to see what is.",
        ),
        ApiError::Code(ErrorCode::AlreadyExists, _) => {
            CommandError::new(ErrorCode::AlreadyExists, "They’re already in this space.")
        }
        other => failed(other),
    }
}

// `/api/v1/vaults/<the space's id><rest>`.
fn route(spaces: &SpaceManager, slug: &str, rest: &str) -> CommandResult<String> {
    let vault_id = spaces
        .vault_of(&Side::Space(slug.to_owned()))
        .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_HERE))?;
    Ok(format!("/api/v1/vaults/{}{rest}", segment(&vault_id)))
}

fn checked_role(role: &str) -> CommandResult<&str> {
    MEMBER_ROLES.contains(&role).then_some(role).ok_or_else(|| {
        CommandError::new(ErrorCode::PathInvalid, "A member is an editor or a viewer.")
    })
}

#[derive(Deserialize)]
struct Added {
    member: Member,
    invite: Option<SentInvite>,
}

// A member just added; `invite` when the email had no account, which made a guest.
#[derive(Debug, Serialize)]
pub struct AddedMember {
    member: Member,
    invite: Option<Invite>,
}

// What a move needs from the app, once the server answers, telling `progress` how it goes.
async fn moves<'a>(
    state: &'a App,
    progress: &'a (dyn Fn(Progress) + Send + Sync),
) -> CommandResult<SpaceMoves<'a>> {
    server_answers(state).await?;
    Ok(SpaceMoves {
        sides: &state.sides,
        spaces: &state.spaces,
        personal: &state.syncer,
        api: state.server.api(),
        session: session(&state.server).await?,
        data_dir: state.server.data_dir(),
        progress,
    })
}

// One version in a space's Recent Changes, `path` as the webview names it; `at` and `actor`
// pass on as the server sends them.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct SpaceChange {
    commit: String,
    at: serde_json::Value,
    path: String,
    user: String,
    #[serde(default)]
    name: String,
    actor: String,
}

// A space's linked repositories, `owner/name`: what linking sends and both link calls answer.
#[derive(Serialize, Deserialize)]
struct Repos {
    repos: Vec<String>,
}

// Links `repos` to the space `slug` on the server, keeping the links it answers with.
async fn link_repos(
    link: &ServerLink,
    spaces: &SpaceManager,
    slug: &str,
    repos: &[String],
) -> CommandResult<Vec<String>> {
    let repos = repos
        .iter()
        .map(|repo| Ok(parse_repo(repo)?.to_string()))
        .collect::<CommandResult<Vec<_>>>()?;
    let path = route(spaces, slug, "/repos")?;
    let session = session(link).await?;
    let linked: Repos = link
        .api()
        .post(&session, &path, &Repos { repos })
        .await
        .map_err(space_failed)?;
    spaces.update(slug, |space| space.repos.clone_from(&linked.repos));
    Ok(linked.repos)
}

// Unlinks `repo` from the space `slug` on the server, keeping the links it answers with.
async fn unlink_repo(
    link: &ServerLink,
    spaces: &SpaceManager,
    slug: &str,
    repo: &str,
) -> CommandResult<Vec<String>> {
    let repo = parse_repo(repo)?;
    let rest = format!("/repos/{}/{}", segment(repo.owner()), segment(repo.name()));
    let path = route(spaces, slug, &rest)?;
    let session = session(link).await?;
    let left: Repos = link
        .api()
        .delete_read(&session, &path)
        .await
        .map_err(space_failed)?;
    spaces.update(slug, |space| space.repos.clone_from(&left.repos));
    Ok(left.repos)
}

// The server's changes with their paths as the webview names them on `side`.
fn qualified(side: &Side, changes: Vec<SpaceChange>) -> Vec<SpaceChange> {
    changes
        .into_iter()
        .map(|change| SpaceChange {
            path: side.qualify(&change.path),
            ..change
        })
        .collect()
}

// The 50 newest changes in the server's vault `vault_id` (`side` here), under note `under`
// when given, before the commit `before` when given.
pub(crate) async fn recent_changes(
    (api, session): (&ServerApi, &Session),
    (vault_id, side): (&str, &Side),
    under: Option<&VaultPath>,
    before: Option<&str>,
) -> CommandResult<Vec<SpaceChange>> {
    let mut query = Vec::new();
    if let Some(page) = under {
        query.push(format!("under={}", segment(page.as_str())));
    }
    if let Some(commit) = before {
        query.push(format!("before={}", segment(commit)));
    }
    let route = match query.is_empty() {
        true => format!("/api/v1/vaults/{}/changes", segment(vault_id)),
        false => format!(
            "/api/v1/vaults/{}/changes?{}",
            segment(vault_id),
            query.join("&")
        ),
    };
    let changes: Vec<SpaceChange> = api.get(session, &route).await.map_err(space_failed)?;
    Ok(qualified(side, changes))
}

impl App {
    // The spaces as last listed by the server; sync lists them again.
    pub fn list_spaces(&self) -> Vec<Space> {
        self.spaces.list()
    }

    // Makes a space owned by this user and opens it here.
    pub async fn create_space(&self, name: String) -> CommandResult<Space> {
        let name = checked_name(&name, "Name the space.")?;
        let session = session(&self.server).await?;
        let created = create_on_server(self.server.api(), &session, &name).await?;
        self.spaces.refresh().await.map_err(failed)?;
        self.spaces
            .space(&created.slug)
            .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_HERE))
    }

    pub async fn rename_space(&self, slug: String, name: String) -> CommandResult<()> {
        let name = checked_name(&name, "Name the space.")?;
        let path = route(&self.spaces, &slug, "")?;
        let session = session(&self.server).await?;
        let body = serde_json::json!({ "name": name });
        let api = self.server.api();
        api.patch_done(&session, &path, &body)
            .await
            .map_err(space_failed)?;
        self.spaces.update(&slug, |space| space.name = name);
        Ok(())
    }

    // Sets what members' agents may do in the space: `read_write`, `read_only` or `none`.
    pub async fn set_space_agents(&self, slug: String, agents: String) -> CommandResult<()> {
        if !AGENT_ACCESS.contains(&agents.as_str()) {
            let message = "Agent access is read and write, read only, or none.";
            return Err(CommandError::new(ErrorCode::PathInvalid, message));
        }
        let path = route(&self.spaces, &slug, "")?;
        let session = session(&self.server).await?;
        let body = serde_json::json!({ "agentAccess": agents });
        let api = self.server.api();
        api.patch_done(&session, &path, &body)
            .await
            .map_err(space_failed)?;
        self.spaces.update(&slug, |space| space.agents = agents);
        Ok(())
    }

    // Deletes the space on the server; it then closes here as any space no longer listed does.
    pub async fn delete_space(&self, slug: String) -> CommandResult<()> {
        let path = route(&self.spaces, &slug, "")?;
        let session = session(&self.server).await?;
        let api = self.server.api();
        api.delete(&session, &path).await.map_err(space_failed)?;
        self.spaces.refresh().await.map_err(failed)
    }

    // Makes the member `user` the space's owner; this user becomes an editor.
    pub async fn transfer_space(&self, slug: String, user: String) -> CommandResult<()> {
        let path = route(&self.spaces, &slug, "/transfer")?;
        let session = session(&self.server).await?;
        let body = serde_json::json!({ "user": user });
        let api = self.server.api();
        api.post_done_with(&session, &path, &body)
            .await
            .map_err(space_failed)?;
        self.spaces.refresh().await.map_err(failed)
    }

    // Links GitHub repositories (`owner/name`) to the space; the owner's only. Answers the
    // space's links, in the order they were linked.
    pub async fn space_link_repos(
        &self,
        slug: String,
        repos: Vec<String>,
    ) -> CommandResult<Vec<String>> {
        link_repos(&self.server, &self.spaces, &slug, &repos).await
    }

    // Unlinks a repository from the space; the owner's only. Answers the links left.
    pub async fn space_unlink_repo(
        &self,
        slug: String,
        repo: String,
    ) -> CommandResult<Vec<String>> {
        unlink_repo(&self.server, &self.spaces, &slug, &repo).await
    }

    pub async fn space_members(&self, slug: String) -> CommandResult<Vec<Member>> {
        let path = route(&self.spaces, &slug, "/members")?;
        let session = session(&self.server).await?;
        let members: Vec<Member> = self
            .server
            .api()
            .get(&session, &path)
            .await
            .map_err(space_failed)?;
        let count = members.len() as u32;
        self.spaces.update(&slug, |space| space.members = count);
        Ok(members)
    }

    // Adds a server user by `user`, or anyone by `email` (with a `name` for a new guest), as an
    // `editor` or `viewer`.
    pub async fn add_space_member(
        &self,
        slug: String,
        user: Option<String>,
        email: Option<String>,
        name: Option<String>,
        role: String,
    ) -> CommandResult<AddedMember> {
        let role = checked_role(&role)?;
        let mut body = person_body(user.as_deref(), email.as_deref(), name.as_deref())?;
        body.insert("role".to_owned(), role.into());
        let path = route(&self.spaces, &slug, "/members")?;
        let session = session(&self.server).await?;
        let added: Added = self
            .server
            .api()
            .post(&session, &path, &body)
            .await
            .map_err(space_failed)?;
        self.spaces.update(&slug, |space| space.members += 1);
        Ok(AddedMember {
            member: added.member,
            invite: added.invite.map(|invite| invite.with_link(&session.url)),
        })
    }

    pub async fn set_space_role(
        &self,
        slug: String,
        user: String,
        role: String,
    ) -> CommandResult<()> {
        let role = checked_role(&role)?;
        let path = route(&self.spaces, &slug, &format!("/members/{}", segment(&user)))?;
        let session = session(&self.server).await?;
        let body = serde_json::json!({ "role": role });
        let api = self.server.api();
        api.patch_done(&session, &path, &body)
            .await
            .map_err(space_failed)
    }

    pub async fn remove_space_member(&self, slug: String, user: String) -> CommandResult<()> {
        let path = route(&self.spaces, &slug, &format!("/members/{}", segment(&user)))?;
        let session = session(&self.server).await?;
        let api = self.server.api();
        api.delete(&session, &path).await.map_err(space_failed)?;
        self.spaces.update(&slug, |space| {
            space.members = space.members.saturating_sub(1)
        });
        Ok(())
    }

    // Makes the Server page at `path` and its sub-pages into a new space named `name`.
    pub async fn make_space(&self, path: String, name: String) -> CommandResult<Space> {
        let name = checked_name(&name, "Name the space.")?;
        let sink = self.sink.as_ref();
        let progress = move |step: Progress| emit(sink, MAKE_SPACE_PROGRESS, step);
        moves(self, &progress).await?.make_space(&path, &name).await
    }

    // Copies the space under a new Server page named after it, then archives it; resolves to
    // that page's path.
    pub async fn space_to_personal(&self, slug: String) -> CommandResult<String> {
        let sink = self.sink.as_ref();
        let progress = move |step: Progress| emit(sink, MAKE_SPACE_PROGRESS, step);
        moves(self, &progress).await?.space_to_personal(&slug).await
    }

    // The 50 newest changes in the space, before the commit `before` when given.
    pub async fn space_changes(
        &self,
        slug: String,
        before: Option<String>,
    ) -> CommandResult<Vec<SpaceChange>> {
        let side = Side::Space(slug);
        let vault_id = self
            .spaces
            .vault_of(&side)
            .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_HERE))?;
        let session = session(&self.server).await?;
        let server = (self.server.api(), &session);
        recent_changes(server, (&vault_id, &side), None, before.as_deref()).await
    }

    // What the change at `commit` did to the space page at `path` (as the webview names it),
    // from the server's history: `{ before, after, hunks }`, `before` null where the change made
    // the page and `after` null where it deleted it.
    pub async fn space_change_versions(
        &self,
        path: String,
        commit: String,
    ) -> CommandResult<ChangeVersions> {
        let (side, page) = match Side::of(&path) {
            (side @ Side::Space(_), page) => (side, VaultPath::parse(page)?),
            _ => {
                let message = "Only a space’s pages have changes on the server.";
                return Err(CommandError::new(ErrorCode::PathInvalid, message));
            }
        };
        let vault_id = self
            .spaces
            .vault_of(&side)
            .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_HERE))?;
        let session = session(&self.server).await?;
        change_versions(self.server.api(), &session, &vault_id, &page, &commit).await
    }

    // The space or shared page the webview is editing, or null when none is.
    pub fn set_editing(&self, path: Option<String>) {
        self.presence.set_editing(path.as_deref());
    }

    // Who else is editing which pages of the space, for the window's first look.
    pub fn space_presence(&self, slug: String) -> Vec<PageEditors> {
        self.presence.of(&Side::Space(slug))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_editors_and_viewers_are_added() {
        assert!(checked_role("editor").is_ok());
        assert!(checked_role("viewer").is_ok());
        assert!(checked_role("owner").is_err());
    }

    #[test]
    fn a_refused_space_call_says_why() {
        let said = |code| serde_json::to_value(space_failed(ApiError::Code(code, None))).unwrap();
        assert_eq!(
            said(ErrorCode::PolicyDenied),
            json!({ "code": "POLICY_DENIED", "message": "Only the space’s owner can do that." }),
        );
        let member = said(ErrorCode::AlreadyExists);
        assert_eq!(member["message"], "They’re already in this space.");
        let offline = serde_json::to_value(space_failed(ApiError::Offline)).unwrap();
        assert_eq!(offline["code"], "SERVER_OFFLINE");
    }

    #[test]
    fn the_servers_own_words_reach_the_user() {
        let said = |code, words: &str| {
            let error = ApiError::Code(code, Some(words.to_owned()));
            serde_json::to_value(space_failed(error)).unwrap()
        };
        assert_eq!(
            said(ErrorCode::PolicyDenied, "A guest can't own a space."),
            json!({ "code": "POLICY_DENIED", "message": "A guest can't own a space." }),
        );
        let member = said(
            ErrorCode::AlreadyExists,
            "They're already a member of this space.",
        );
        assert_eq!(member["message"], "They're already a member of this space.");
        // "space does not exist" is the server's, not for people.
        let gone = said(ErrorCode::NotFound, "space does not exist");
        assert_eq!(gone["code"], "NOT_FOUND");
        assert_ne!(gone["message"], "space does not exist");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn linking_and_unlinking_repositories_update_the_listed_space() {
        let fake = crate::spaces::tests::fake(&[("team", "owner", false)]).await;
        fake.manager.refresh().await.unwrap();
        let (link, spaces) = (&fake.link, &fake.manager);
        let repos_of = || spaces.space("team").unwrap().repos;
        assert_eq!(repos_of(), ["acme/team"]);

        let names = [" acme/app ".to_owned(), "ACME/TEAM".to_owned()];
        let linked = link_repos(link, spaces, "team", &names).await.unwrap();
        assert_eq!(linked, ["acme/team", "acme/app"]);
        assert_eq!(repos_of(), ["acme/team", "acme/app"]);

        let left = unlink_repo(link, spaces, "team", "Acme/Team")
            .await
            .unwrap();
        assert_eq!(left, ["acme/app"]);
        assert_eq!(repos_of(), ["acme/app"]);

        // A bad name is refused in words before anything is sent.
        let error = link_repos(link, spaces, "team", &["acme".to_owned()])
            .await
            .unwrap_err();
        assert_eq!(
            error.message(),
            Some("That isn’t a repository. Write it as owner/name.")
        );
        assert!(unlink_repo(link, spaces, "team", "a/b/c").await.is_err());
        assert_eq!(repos_of(), ["acme/app"]);
        // A space not listed here isn't asked about.
        let gone = link_repos(link, spaces, "gone", &["acme/app".to_owned()]).await;
        assert_eq!(gone.unwrap_err().code(), ErrorCode::NotFound);
        fake.manager.stop();
    }

    #[test]
    fn changes_name_their_pages_in_the_space() {
        let changes: Vec<SpaceChange> = serde_json::from_value(json!([{
            "commit": "abc", "at": 1700000000, "path": "plan.md",
            "user": "bea", "name": "Bea", "actor": "human",
        }]))
        .unwrap();
        let named = qualified(&Side::Space("team".to_owned()), changes);
        assert_eq!(
            serde_json::to_value(named).unwrap(),
            json!([{
                "commit": "abc", "at": 1700000000, "path": "space:team:plan.md",
                "user": "bea", "name": "Bea", "actor": "human",
            }]),
        );
    }

    #[test]
    fn a_new_member_comes_with_an_invite_link_when_one_was_made() {
        let sent: SentInvite =
            serde_json::from_value(json!({ "code": "ABCDE-FGHIJ", "emailed": false })).unwrap();
        let added = AddedMember {
            member: Member {
                user: "g-1".to_owned(),
                name: "Gus".to_owned(),
                email: "gus@example.com".to_owned(),
                role: "viewer".to_owned(),
                guest: true,
            },
            invite: Some(sent.with_link("https://notes.example.com")),
        };
        let shape = serde_json::to_value(added).unwrap();
        assert_eq!(shape["member"]["guest"], true);
        assert_eq!(shape["invite"]["code"], "ABCDE-FGHIJ");
        assert!(
            shape["invite"]["link"]
                .as_str()
                .unwrap()
                .starts_with("cortexmd://join")
        );
    }
}
