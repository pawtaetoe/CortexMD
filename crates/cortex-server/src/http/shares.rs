// An owner's page shares (docs/06 §10, Invite-Only Shares): who a page of their personal
// vault is shared with, directly and through a page above it, adding and ending shares,
// what a move would change, and their shared pages. Pages in a space are shared through its
// members; anyone but the owner is told the vault doesn't exist.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use vault_core::{Actor, ActorKind, ErrorCode, VaultPath};

use crate::db::shares::ShareRow;
use crate::domain::directory::{DeviceSession, DirectoryError, LoginCode, VaultKind};
use crate::domain::shares::{self, SharedPage};
use crate::domain::spaces::NewMember;
use crate::domain::vault_host::HostedVault;
use crate::http::people::send_invite;
use crate::http::sync::on_vault;
use crate::http::vaults::{accessible, change};
use crate::http::{ApiError, AppState, blocking};

// Moving a page to the device only, outside the server.
const LOCAL: &str = "local";
// Page ids one forget may name; a Bin batch is a page and its sub-pages.
const MAX_FORGOTTEN: usize = 10_000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Forgotten {
    page_ids: Vec<String>,
}

#[derive(Deserialize)]
pub struct PageQuery {
    path: String,
}

#[derive(Deserialize)]
pub struct UnshareQuery {
    path: String,
    user: String,
}

#[derive(Deserialize)]
pub struct ImpactQuery {
    path: String,
    to: String,
}

#[derive(Deserialize)]
pub struct AddShare {
    user: Option<String>,
    email: Option<String>,
    name: Option<String>,
    level: String,
}

#[derive(Serialize)]
pub struct Share {
    user: String,
    name: String,
    email: String,
    level: String,
    guest: bool,
}

impl From<ShareRow> for Share {
    fn from(share: ShareRow) -> Self {
        Self {
            user: share.user,
            name: share.name,
            email: share.email,
            level: share.level,
            guest: share.guest,
        }
    }
}

#[derive(Serialize)]
pub struct Via {
    pub(crate) path: String,
    pub(crate) title: String,
}

#[derive(Serialize)]
pub struct Inherited {
    user: String,
    name: String,
    level: String,
    via: Via,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageShares {
    page_id: Option<String>,
    direct: Vec<Share>,
    inherited: Vec<Inherited>,
}

#[derive(Serialize)]
pub struct Added {
    share: Share,
    // Only for a guest account made by this share.
    invite: Option<ShareInvite>,
}

#[derive(Serialize)]
pub struct ShareInvite {
    code: String,
    emailed: bool,
}

#[derive(Serialize)]
pub struct SharedPageEntry {
    path: String,
    people: usize,
    links: usize,
}

#[derive(Serialize)]
pub struct Impact {
    losing: Vec<String>,
    gaining: Vec<String>,
    links: usize,
}

// The caller's own personal vault `vault_id`.
pub(crate) async fn owned(
    state: &AppState,
    session: &DeviceSession,
    vault_id: &str,
) -> Result<Arc<HostedVault>, ApiError> {
    let (vault, access) = accessible(state, session, vault_id).await?;
    match access.kind {
        VaultKind::Personal => Ok(vault),
        VaultKind::Space => Err(ApiError::denied(
            "Pages in a space are shared through the space's members.",
        )),
    }
}

pub(crate) fn note(path: &str) -> Result<VaultPath, ApiError> {
    let path = VaultPath::parse(path)?;
    match path.is_note() {
        true => Ok(path),
        false => Err(ApiError::not_found("page")),
    }
}

async fn vault_shares(state: &AppState, vault_id: &str) -> Result<Vec<ShareRow>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let vault_id = vault_id.to_owned();
    blocking(move || Ok(directory.vault_shares(&vault_id)?)).await
}

// The page id of each public link made from `vault_id`, once per link.
async fn link_pages(state: &AppState, vault_id: &str) -> Result<Vec<String>, ApiError> {
    let directory = Arc::clone(&state.directory);
    let vault_id = vault_id.to_owned();
    let links = blocking(move || Ok(directory.vault_links(&vault_id)?)).await?;
    Ok(links.into_iter().map(|link| link.page_id).collect())
}

pub async fn list(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<PageQuery>,
) -> Result<Json<PageShares>, ApiError> {
    let vault = owned(&state, &session, &vault_id).await?;
    let path = note(&query.path)?;
    let (page, above) = on_vault(&vault.service, move |vault| {
        Ok((
            shares::page_at(vault, &path)?,
            shares::ancestors(vault, path.as_str())?,
        ))
    })
    .await?;
    let all = vault_shares(&state, &vault_id).await?;
    let direct = all
        .iter()
        .filter(|share| Some(&share.page_id) == page.page_id.as_ref())
        .cloned()
        .map(Share::from)
        .collect();
    let mut inherited = Vec::new();
    for ancestor in &above {
        for share in all
            .iter()
            .filter(|share| Some(&share.page_id) == ancestor.page_id.as_ref())
        {
            inherited.push(Inherited {
                user: share.user.clone(),
                name: share.name.clone(),
                level: share.level.clone(),
                via: Via {
                    path: ancestor.path.clone(),
                    title: ancestor.title.clone(),
                },
            });
        }
    }
    Ok(Json(PageShares {
        page_id: page.page_id,
        direct,
        inherited,
    }))
}

pub async fn put(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<PageQuery>,
    Json(add): Json<AddShare>,
) -> Result<Json<Added>, ApiError> {
    let vault = owned(&state, &session, &vault_id).await?;
    let new = match (add.user, add.email) {
        (Some(user), _) => NewMember::User(user),
        (None, Some(email)) => NewMember::Email {
            email,
            name: add.name,
        },
        (None, None) => return Err(DirectoryError::NoMemberGiven.into()),
    };
    let path = note(&query.path)?;
    let actor = Actor::new(&session.user.name, ActorKind::Sync);
    let page = change(&state, &session, &vault, move |vault| {
        vault.assign_page_id(&path, &actor)?;
        shares::page_at(vault, &path)
    })
    .await?;
    let page_id = page.page_id.clone().unwrap_or_default();
    let directory = Arc::clone(&state.directory);
    let added = blocking(move || {
        directory.check_signed_in(&session)?;
        let added = directory.share_page(&session.user, &page_id, &new, &add.level)?;
        directory.set_page_found(&vault_id, &page_id, Some((&page.path, &page.title)))?;
        let user = directory.user(&added.share.user)?;
        Ok((added, user))
    })
    .await?;
    let (added, user) = added;
    tracing::info!(user = %user.name, "Page shared");
    let invite = match added.invite {
        Some(code) => {
            let invite = send_invite(&state, LoginCode { user, code }).await;
            Some(ShareInvite {
                code: invite.code,
                emailed: invite.emailed,
            })
        }
        None => None,
    };
    Ok(Json(Added {
        share: added.share.into(),
        invite,
    }))
}

pub async fn remove(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<UnshareQuery>,
) -> Result<StatusCode, ApiError> {
    let vault = owned(&state, &session, &vault_id).await?;
    let path = note(&query.path)?;
    let page = on_vault(&vault.service, move |vault| shares::page_at(vault, &path)).await?;
    let page_id = page.page_id.ok_or_else(|| ApiError::not_found("share"))?;
    let directory = Arc::clone(&state.directory);
    blocking(move || {
        directory.check_signed_in(&session)?;
        Ok(directory.unshare_page(&vault_id, &page_id, &query.user)?)
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// Ends every share of the page and of each page below it.
pub async fn end(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<PageQuery>,
) -> Result<StatusCode, ApiError> {
    let vault = owned(&state, &session, &vault_id).await?;
    let path = note(&query.path)?;
    let ids = on_vault(&vault.service, move |vault| {
        shares::page_at(vault, &path)?;
        shares::subtree_page_ids(vault, &path)
    })
    .await?;
    let directory = Arc::clone(&state.directory);
    blocking(move || {
        directory.check_signed_in(&session)?;
        Ok(directory.end_page_shares(&vault_id, &ids)?)
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// Ends the shares of pages deleted forever from the owner's Bin (docs/06 §10, Decided
// Defaults 19), by the ids they held; an id some page still holds keeps its shares.
pub async fn forget(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Json(forgotten): Json<Forgotten>,
) -> Result<StatusCode, ApiError> {
    let vault = owned(&state, &session, &vault_id).await?;
    if forgotten.page_ids.len() > MAX_FORGOTTEN {
        return Err(ApiError::Code(
            ErrorCode::PathInvalid,
            Some("Too many pages at once.".to_owned()),
        ));
    }
    let ids = forgotten.page_ids;
    let gone = on_vault(&vault.service, move |vault| {
        let found = shares::locate_all(vault, &ids)?;
        Ok(ids
            .into_iter()
            .filter(|id| !found.contains_key(id))
            .collect::<Vec<_>>())
    })
    .await?;
    let directory = Arc::clone(&state.directory);
    blocking(move || {
        directory.check_signed_in(&session)?;
        Ok(directory.end_page_shares(&vault_id, &gone)?)
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// Each shared page found in the vault, with how many people and public links it has.
pub async fn shared_pages(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
) -> Result<Json<Vec<SharedPageEntry>>, ApiError> {
    let vault = owned(&state, &session, &vault_id).await?;
    let mut counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for share in vault_shares(&state, &vault_id).await? {
        counts.entry(share.page_id).or_default().0 += 1;
    }
    for page_id in link_pages(&state, &vault_id).await? {
        counts.entry(page_id).or_default().1 += 1;
    }
    let ids: Vec<String> = counts.keys().cloned().collect();
    let found = on_vault(&vault.service, move |vault| shares::locate_all(vault, &ids)).await?;
    let mut pages: Vec<SharedPageEntry> = found
        .into_iter()
        .map(|(page_id, path)| {
            let (people, links) = counts.get(&page_id).copied().unwrap_or_default();
            SharedPageEntry {
                path: path.as_str().to_owned(),
                people,
                links,
            }
        })
        .collect();
    pages.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Json(pages))
}

// Who would lose or gain the page if it moved to `to` (a page path, or `local`).
pub async fn impact(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<ImpactQuery>,
) -> Result<Json<Impact>, ApiError> {
    let vault = owned(&state, &session, &vault_id).await?;
    let path = note(&query.path)?;
    let to = match query.to.as_str() {
        LOCAL => None,
        to => Some(note(to)?),
    };
    let (page, now, then) = on_vault(&vault.service, move |vault| {
        let page = shares::page_at(vault, &path)?;
        let now = shares::ancestors(vault, path.as_str())?;
        let then = match &to {
            Some(to) => shares::ancestors(vault, to.as_str())?,
            None => Vec::new(),
        };
        Ok((page, now, then))
    })
    .await?;
    let all = vault_shares(&state, &vault_id).await?;
    let names = |pages: &[SharedPage]| -> BTreeSet<String> {
        all.iter()
            .filter(|share| {
                pages
                    .iter()
                    .any(|page| page.page_id.as_ref() == Some(&share.page_id))
            })
            .map(|share| share.name.clone())
            .collect()
    };
    let (before, after) = (names(&now), names(&then));
    let mut losing: BTreeSet<String> = before.difference(&after).cloned().collect();
    if query.to == LOCAL {
        losing.extend(names(std::slice::from_ref(&page)));
    }
    let gaining = after.difference(&before).cloned().collect();
    // Links on a page above it that the new place isn't under, and to Local its own too.
    let held = |pages: &[SharedPage], page_id: &String| {
        pages
            .iter()
            .any(|page| page.page_id.as_ref() == Some(page_id))
    };
    let links = link_pages(&state, &vault_id)
        .await?
        .iter()
        .filter(|page_id| {
            (held(&now, page_id) && !held(&then, page_id))
                || (query.to == LOCAL && page.page_id.as_ref() == Some(*page_id))
        })
        .count();
    Ok(Json(Impact {
        losing: losing.into_iter().collect(),
        gaining,
        links,
    }))
}
