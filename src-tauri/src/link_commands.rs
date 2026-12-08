// The public link commands (docs/agent/phase7-plan.md, 7d Contract): a thin layer over
// `public_links` for the user's own Server pages, named as the webview names them.

use tauri::State;
use vault_core::{ErrorCode, VaultPath};

use crate::AppState;
use crate::commands::{CommandError, CommandResult};
use crate::public_links::{
    IssuedLink, LinkChanges, LinkEntry, LinkError, NewLinkSettings, OwnLinks, PageLinks,
};
use crate::server_api::ApiError;
use crate::share_commands::{own_page, own_vault, share_failed};

const NO_ADDRESS: &str =
    "This device doesn’t have this link’s address. Make a new code to copy it.";
const LINK_GONE: &str = "That link isn’t there anymore. Open Share again to see the page’s links.";
const NO_STORE: &str = "The credential store couldn’t be read. Unlock it, then try again.";

// A failed link call in words for the user.
fn link_failed(error: LinkError) -> CommandError {
    match error {
        LinkError::Api(error) => share_failed(error),
        LinkError::Invalid(said) => CommandError::new(ErrorCode::PathInvalid, said),
        LinkError::NoAddress => CommandError::new(ErrorCode::NotFound, NO_ADDRESS),
        LinkError::Store(error) => {
            eprintln!("Couldn't read a public link's address: {error}");
            CommandError::new(ErrorCode::Internal, NO_STORE)
        }
    }
}

// As `link_failed`, for a call naming one link, which may have been revoked elsewhere.
fn one_link_failed(error: LinkError) -> CommandError {
    match error {
        LinkError::Api(ApiError::Code(ErrorCode::NotFound, _)) => {
            CommandError::new(ErrorCode::NotFound, LINK_GONE)
        }
        other => link_failed(other),
    }
}

async fn own_links(state: &AppState) -> CommandResult<OwnLinks<'_>> {
    let (session, vault_id) = own_vault(state).await?;
    Ok(OwnLinks {
        api: state.server.api(),
        session,
        vault_id,
        addresses: state.links.as_ref(),
    })
}

async fn on_page<'a>(state: &'a AppState, path: &str) -> CommandResult<(OwnLinks<'a>, VaultPath)> {
    let page = own_page(path)?;
    Ok((own_links(state).await?, page))
}

// The links on the page at `path` and on the pages above it.
#[tauri::command]
pub async fn page_links(state: State<'_, AppState>, path: String) -> CommandResult<PageLinks> {
    let (links, page) = on_page(&state, &path).await?;
    links.list(&page).await.map_err(link_failed)
}

// A new link on the page at `path`, with its full address, shown this once.
#[tauri::command]
pub async fn create_link(
    state: State<'_, AppState>,
    path: String,
    settings: NewLinkSettings,
) -> CommandResult<IssuedLink> {
    let (links, page) = on_page(&state, &path).await?;
    let made = links.create(&page, &settings).await.map_err(link_failed)?;
    state.spaces.refresh_soon();
    Ok(made)
}

// The full address of link `id`, if this device made it or gave it its code.
#[tauri::command]
pub async fn copy_link(state: State<'_, AppState>, id: String) -> CommandResult<String> {
    let links = own_links(&state).await?;
    links.copy(&id).await.map_err(link_failed)
}

#[tauri::command]
pub async fn update_link(
    state: State<'_, AppState>,
    path: String,
    id: String,
    change: LinkChanges,
) -> CommandResult<LinkEntry> {
    let (links, page) = on_page(&state, &path).await?;
    links
        .update(&page, &id, &change)
        .await
        .map_err(one_link_failed)
}

// Replaces link `id`'s code, ending its old address; the new one is shown this once.
#[tauri::command]
pub async fn new_link_code(
    state: State<'_, AppState>,
    path: String,
    id: String,
) -> CommandResult<IssuedLink> {
    let (links, page) = on_page(&state, &path).await?;
    links.new_code(&page, &id).await.map_err(one_link_failed)
}

#[tauri::command]
pub async fn revoke_link(
    state: State<'_, AppState>,
    path: String,
    id: String,
) -> CommandResult<()> {
    let (links, page) = on_page(&state, &path).await?;
    links.revoke(&page, &id).await.map_err(link_failed)?;
    state.spaces.refresh_soon();
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::public_links::NOT_A_LEVEL;

    fn said(error: CommandError) -> serde_json::Value {
        serde_json::to_value(error).unwrap()
    }

    #[test]
    fn a_failed_link_call_says_what_to_do() {
        assert_eq!(
            said(link_failed(LinkError::NoAddress)),
            json!({ "code": "NOT_FOUND", "message": NO_ADDRESS })
        );
        assert_eq!(
            said(link_failed(LinkError::Invalid(NOT_A_LEVEL))),
            json!({ "code": "PATH_INVALID", "message": NOT_A_LEVEL })
        );
        assert_eq!(
            said(link_failed(LinkError::Store("locked".to_owned())))["message"],
            NO_STORE
        );
        let off = "Public links are off on this server.";
        let denied = ApiError::Code(ErrorCode::PolicyDenied, Some(off.to_owned()));
        assert_eq!(said(link_failed(LinkError::Api(denied)))["message"], off);
    }

    #[test]
    fn a_link_revoked_elsewhere_is_named_as_gone() {
        let gone = ApiError::Code(ErrorCode::NotFound, Some("link does not exist".to_owned()));
        assert_eq!(
            said(one_link_failed(LinkError::Api(gone)))["message"],
            LINK_GONE
        );
        assert_eq!(
            said(one_link_failed(LinkError::Api(ApiError::Offline)))["code"],
            "SERVER_OFFLINE"
        );
    }
}
