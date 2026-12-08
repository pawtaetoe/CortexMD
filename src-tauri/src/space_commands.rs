// Shared spaces (docs/06 §2, §6, §8; docs/agent/phase7-plan.md 7b): listing, managing and
// membership through the server's routes with this device's token, Make into a space… and
// Move back to personal, Recent changes, and presence.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use vault_core::{ErrorCode, VaultPath};

use crate::AppState;
use crate::account_commands::{checked_name, failed, invalid, segment, session};
use crate::commands::{CommandError, CommandResult};
use crate::join_link;
use crate::peers::checked_email;
use crate::presence::PageEditors;
use crate::server_api::ApiError;
use crate::server_commands::server_answers;
use crate::sides::Side;
use crate::space_history::{ChangeVersions, change_versions};
use crate::space_moves::{Progress, SpaceMoves, create_space as create_on_server};
use crate::spaces::{AGENT_ACCESS, Member, Space};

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
fn route(state: &AppState, slug: &str, rest: &str) -> CommandResult<String> {
    let vault_id = state
        .spaces
        .vault_id(slug)
        .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_HERE))?;
    Ok(format!("/api/v1/vaults/{}{rest}", segment(&vault_id)))
}

fn checked_role(role: &str) -> CommandResult<&str> {
    MEMBER_ROLES.contains(&role).then_some(role).ok_or_else(|| {
        CommandError::new(ErrorCode::PathInvalid, "A member is an editor or a viewer.")
    })
}

// The spaces as last listed by the server; sync lists them again.
#[tauri::command]
pub fn list_spaces(state: State<'_, AppState>) -> Vec<Space> {
    state.spaces.list()
}

// Makes a space owned by this user and opens it here.
#[tauri::command]
pub async fn create_space(state: State<'_, AppState>, name: String) -> CommandResult<Space> {
    let name = checked_name(&name, "Name the space.")?;
    let session = session(&state.server).await?;
    let created = create_on_server(state.server.api(), &session, &name).await?;
    state.spaces.refresh().await.map_err(failed)?;
    state
        .spaces
        .space(&created.slug)
        .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_HERE))
}

#[tauri::command]
pub async fn rename_space(
    state: State<'_, AppState>,
    slug: String,
    name: String,
) -> CommandResult<()> {
    let name = checked_name(&name, "Name the space.")?;
    let path = route(&state, &slug, "")?;
    let session = session(&state.server).await?;
    let body = serde_json::json!({ "name": name });
    let api = state.server.api();
    api.patch_done(&session, &path, &body)
        .await
        .map_err(space_failed)?;
    state.spaces.update(&slug, |space| space.name = name);
    Ok(())
}

// Sets what members' agents may do in the space: `read_write`, `read_only` or `none`.
#[tauri::command]
pub async fn set_space_agents(
    state: State<'_, AppState>,
    slug: String,
    agents: String,
) -> CommandResult<()> {
    if !AGENT_ACCESS.contains(&agents.as_str()) {
        let message = "Agent access is read and write, read only, or none.";
        return Err(CommandError::new(ErrorCode::PathInvalid, message));
    }
    let path = route(&state, &slug, "")?;
    let session = session(&state.server).await?;
    let body = serde_json::json!({ "agentAccess": agents });
    let api = state.server.api();
    api.patch_done(&session, &path, &body)
        .await
        .map_err(space_failed)?;
    state.spaces.update(&slug, |space| space.agents = agents);
    Ok(())
}

// Deletes the space on the server; it then closes here as any space no longer listed does.
#[tauri::command]
pub async fn delete_space(state: State<'_, AppState>, slug: String) -> CommandResult<()> {
    let path = route(&state, &slug, "")?;
    let session = session(&state.server).await?;
    let api = state.server.api();
    api.delete(&session, &path).await.map_err(space_failed)?;
    state.spaces.refresh().await.map_err(failed)
}

// Makes the member `user` the space's owner; this user becomes an editor.
#[tauri::command]
pub async fn transfer_space(
    state: State<'_, AppState>,
    slug: String,
    user: String,
) -> CommandResult<()> {
    let path = route(&state, &slug, "/transfer")?;
    let session = session(&state.server).await?;
    let body = serde_json::json!({ "user": user });
    let api = state.server.api();
    api.post_done_with(&session, &path, &body)
        .await
        .map_err(space_failed)?;
    state.spaces.refresh().await.map_err(failed)
}

#[tauri::command]
pub async fn space_members(state: State<'_, AppState>, slug: String) -> CommandResult<Vec<Member>> {
    let path = route(&state, &slug, "/members")?;
    let session = session(&state.server).await?;
    let members: Vec<Member> = state
        .server
        .api()
        .get(&session, &path)
        .await
        .map_err(space_failed)?;
    let count = members.len() as u32;
    state.spaces.update(&slug, |space| space.members = count);
    Ok(members)
}

#[derive(Deserialize)]
struct Added {
    member: Member,
    invite: Option<InviteCode>,
}

#[derive(Deserialize)]
struct InviteCode {
    code: String,
    emailed: bool,
}

// A member just added; `invite` when the email had no account, which made a guest.
#[derive(Debug, Serialize)]
pub struct AddedMember {
    member: Member,
    invite: Option<MemberInvite>,
}

#[derive(Debug, Serialize)]
pub struct MemberInvite {
    code: String,
    emailed: bool,
    link: String,
}

// Adds a server user by `user`, or anyone by `email` (with a `name` for a new guest), as an
// `editor` or `viewer`.
#[tauri::command]
pub async fn add_space_member(
    state: State<'_, AppState>,
    slug: String,
    user: Option<String>,
    email: Option<String>,
    name: Option<String>,
    role: String,
) -> CommandResult<AddedMember> {
    let role = checked_role(&role)?;
    let mut body = serde_json::Map::new();
    body.insert("role".to_owned(), role.into());
    match (user.as_deref().map(str::trim), email.as_deref()) {
        (Some(user), _) if !user.is_empty() => {
            body.insert("user".to_owned(), user.into());
        }
        (_, Some(email)) => {
            let email = checked_email(email).map_err(invalid)?;
            body.insert("email".to_owned(), email.into());
        }
        _ => {
            let message = "Choose someone, or enter their email.";
            return Err(CommandError::new(ErrorCode::PathInvalid, message));
        }
    }
    if let Some(name) = name.as_deref().filter(|name| !name.trim().is_empty()) {
        let name = checked_name(name, "Enter the person’s name.")?;
        body.insert("name".to_owned(), name.into());
    }
    let path = route(&state, &slug, "/members")?;
    let session = session(&state.server).await?;
    let added: Added = state
        .server
        .api()
        .post(&session, &path, &body)
        .await
        .map_err(space_failed)?;
    state.spaces.update(&slug, |space| space.members += 1);
    Ok(AddedMember {
        member: added.member,
        invite: added.invite.map(|invite| MemberInvite {
            link: join_link::build(&session.url, &invite.code),
            code: invite.code,
            emailed: invite.emailed,
        }),
    })
}

#[tauri::command]
pub async fn set_space_role(
    state: State<'_, AppState>,
    slug: String,
    user: String,
    role: String,
) -> CommandResult<()> {
    let role = checked_role(&role)?;
    let path = route(&state, &slug, &format!("/members/{}", segment(&user)))?;
    let session = session(&state.server).await?;
    let body = serde_json::json!({ "role": role });
    let api = state.server.api();
    api.patch_done(&session, &path, &body)
        .await
        .map_err(space_failed)
}

#[tauri::command]
pub async fn remove_space_member(
    state: State<'_, AppState>,
    slug: String,
    user: String,
) -> CommandResult<()> {
    let path = route(&state, &slug, &format!("/members/{}", segment(&user)))?;
    let session = session(&state.server).await?;
    let api = state.server.api();
    api.delete(&session, &path).await.map_err(space_failed)?;
    state.spaces.update(&slug, |space| {
        space.members = space.members.saturating_sub(1)
    });
    Ok(())
}

// What a move needs from the app, once the server answers, telling `progress` how it goes.
async fn moves<'a>(
    state: &'a AppState,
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

// Makes the Server page at `path` and its sub-pages into a new space named `name`.
#[tauri::command]
pub async fn make_space(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    name: String,
) -> CommandResult<Space> {
    let name = checked_name(&name, "Name the space.")?;
    let progress = move |step: Progress| {
        let _ = app.emit(MAKE_SPACE_PROGRESS, step);
    };
    moves(&state, &progress)
        .await?
        .make_space(&path, &name)
        .await
}

// Copies the space under a new Server page named after it, then archives it; resolves to
// that page's path.
#[tauri::command]
pub async fn space_to_personal(
    app: AppHandle,
    state: State<'_, AppState>,
    slug: String,
) -> CommandResult<String> {
    let progress = move |step: Progress| {
        let _ = app.emit(MAKE_SPACE_PROGRESS, step);
    };
    moves(&state, &progress)
        .await?
        .space_to_personal(&slug)
        .await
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

// The server's changes with their paths as the webview names them.
fn qualified(slug: String, changes: Vec<SpaceChange>) -> Vec<SpaceChange> {
    let side = Side::Space(slug);
    changes
        .into_iter()
        .map(|change| SpaceChange {
            path: side.qualify(&change.path),
            ..change
        })
        .collect()
}

// The 50 newest changes in the space, before the commit `before` when given.
#[tauri::command]
pub async fn space_changes(
    state: State<'_, AppState>,
    slug: String,
    before: Option<String>,
) -> CommandResult<Vec<SpaceChange>> {
    let query = match before.as_deref() {
        Some(commit) => format!("/changes?before={}", segment(commit)),
        None => "/changes".to_owned(),
    };
    let path = route(&state, &slug, &query)?;
    let session = session(&state.server).await?;
    let changes: Vec<SpaceChange> = state
        .server
        .api()
        .get(&session, &path)
        .await
        .map_err(space_failed)?;
    Ok(qualified(slug, changes))
}

// What the change at `commit` did to the space page at `path` (as the webview names it),
// from the server's history: `{ before, after, hunks }`, `before` null where the change made
// the page and `after` null where it deleted it.
#[tauri::command]
pub async fn space_change_versions(
    state: State<'_, AppState>,
    path: String,
    commit: String,
) -> CommandResult<ChangeVersions> {
    let (slug, page) = match Side::of(&path) {
        (Side::Space(slug), page) => (slug, VaultPath::parse(page)?),
        _ => {
            let message = "Only a space’s pages have changes on the server.";
            return Err(CommandError::new(ErrorCode::PathInvalid, message));
        }
    };
    let vault_id = state
        .spaces
        .vault_id(&slug)
        .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_HERE))?;
    let session = session(&state.server).await?;
    change_versions(state.server.api(), &session, &vault_id, &page, &commit).await
}

// The space page the webview is editing, or null when none is.
#[tauri::command]
pub fn set_editing(state: State<'_, AppState>, path: Option<String>) {
    state.presence.set_editing(path.as_deref());
}

// Who else is editing which pages of the space, for the window's first look.
#[tauri::command]
pub fn space_presence(state: State<'_, AppState>, slug: String) -> Vec<PageEditors> {
    state.presence.of(&slug)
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

    #[test]
    fn changes_name_their_pages_in_the_space() {
        let changes: Vec<SpaceChange> = serde_json::from_value(json!([{
            "commit": "abc", "at": 1700000000, "path": "plan.md",
            "user": "bea", "name": "Bea", "actor": "human",
        }]))
        .unwrap();
        let named = qualified("team".to_owned(), changes);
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
        let added = AddedMember {
            member: Member {
                user: "g-1".to_owned(),
                name: "Gus".to_owned(),
                email: "gus@example.com".to_owned(),
                role: "viewer".to_owned(),
                guest: true,
            },
            invite: Some(MemberInvite {
                code: "ABCDE-FGHIJ".to_owned(),
                emailed: false,
                link: join_link::build("https://notes.example.com", "ABCDE-FGHIJ"),
            }),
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
