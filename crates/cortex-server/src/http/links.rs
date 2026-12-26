// `GET|POST|PATCH|DELETE /api/v1/vaults/{vault_id}/links?path=` (docs/02 §1; docs/06 §10,
// Public Links): the owner's public links on one page, own and inherited from a page above
// it. A link's full address is sent only when it is made or given a new code, as the server
// keeps no code; a password is only ever received. Owner-only, as the share routes.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Deserializer, Serialize};
use vault_core::{Actor, ActorKind};

use crate::db::links::LinkRow;
use crate::domain::directory::{DeviceSession, DirectoryError};
use crate::domain::links::{LinkChange, LinkLevel, LinkScope, NewLink, PublicLinks, strong_enough};
use crate::domain::passwords::{MAX_PASSWORD_CHARS, PasswordError};
use crate::domain::shares;
use crate::http::shares::{Via, note, owned};
use crate::http::sync::on_vault;
use crate::http::vaults::change;
use crate::http::{ApiError, AppState, blocking};

#[derive(Deserialize)]
pub struct PageQuery {
    path: String,
}

#[derive(Deserialize)]
pub struct LinkQuery {
    path: String,
    id: String,
}

// A field that may be sent as `null` to clear it: absent is `None`, `null` is `Some(None)`.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkSettings {
    level: Option<String>,
    #[serde(default, deserialize_with = "present")]
    expires_at: Option<Option<i64>>,
    slug: Option<String>,
    #[serde(default, deserialize_with = "present")]
    name: Option<Option<String>>,
    scope: Option<String>,
    show_preview: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    password: Option<Option<String>>,
    // PATCH only: replace the code, ending the old address.
    #[serde(default)]
    new_code: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkEntry {
    id: String,
    level: String,
    slug: String,
    name: Option<String>,
    scope: String,
    show_preview: bool,
    password: bool,
    expires_at: Option<i64>,
    created_at: i64,
    active: bool,
    // The page above this one the link is on, for an inherited link.
    #[serde(skip_serializing_if = "Option::is_none")]
    via: Option<Via>,
}

impl LinkEntry {
    fn of(link: LinkRow, via: Option<Via>) -> Self {
        Self {
            id: link.link_id,
            level: link.level,
            slug: link.slug,
            name: link.name,
            scope: link.scope,
            show_preview: link.show_preview,
            password: link.password_hash.is_some(),
            expires_at: link.expires_at,
            created_at: link.created_at,
            active: link.active,
            via,
        }
    }
}

#[derive(Serialize)]
pub struct PageLinks {
    // Whether this server serves public links at all.
    available: bool,
    links: Vec<LinkEntry>,
}

// A link with its full address, sent once.
#[derive(Serialize)]
pub struct Issued {
    link: LinkEntry,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

fn links_on(state: &AppState) -> Result<Arc<PublicLinks>, ApiError> {
    state
        .links
        .clone()
        .ok_or_else(|| ApiError::denied("Public links are off on this server."))
}

// The owner's change from `settings`, hashing a new password.
async fn change_of(
    links: Option<&PublicLinks>,
    settings: &LinkSettings,
) -> Result<LinkChange, ApiError> {
    let level = match &settings.level {
        Some(level) => Some(LinkLevel::parse(level).ok_or(DirectoryError::InvalidLinkLevel)?),
        None => None,
    };
    let scope = match &settings.scope {
        Some(scope) => Some(LinkScope::parse(scope).ok_or(DirectoryError::InvalidLinkScope)?),
        None => None,
    };
    let password = match &settings.password {
        Some(Some(password)) => {
            if password.is_empty() || password.chars().count() > MAX_PASSWORD_CHARS {
                return Err(ApiError::denied("A link password is 1 to 256 characters."));
            }
            let links =
                links.ok_or_else(|| ApiError::denied("Public links are off on this server."))?;
            let hashed = links
                .passwords
                .hash(password.clone())
                .await
                .map_err(password_error)?;
            Some(Some((hashed, strong_enough(password))))
        }
        Some(None) => Some(None),
        None => None,
    };
    Ok(LinkChange {
        level,
        expires_at: settings.expires_at,
        slug: settings.slug.clone(),
        name: settings.name.clone(),
        scope,
        show_preview: settings.show_preview,
        password,
    })
}

fn password_error(error: PasswordError) -> ApiError {
    match error {
        PasswordError::Busy => ApiError::RateLimited(std::time::Duration::from_secs(1)),
        PasswordError::Failed(error) => ApiError::Internal(error),
    }
}

pub async fn list(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<PageQuery>,
) -> Result<Json<PageLinks>, ApiError> {
    let vault = owned(&state, &session, &vault_id).await?;
    let path = note(&query.path)?;
    let (page, above) = on_vault(&vault.service, move |vault| {
        Ok((
            shares::page_at(vault, &path)?,
            shares::ancestors(vault, path.as_str())?,
        ))
    })
    .await?;
    let directory = Arc::clone(&state.directory);
    let all = blocking(move || Ok(directory.vault_links(&vault_id)?)).await?;
    let mut links: Vec<LinkEntry> = all
        .iter()
        .filter(|link| Some(&link.page_id) == page.page_id.as_ref())
        .cloned()
        .map(|link| LinkEntry::of(link, None))
        .collect();
    for ancestor in &above {
        for link in all
            .iter()
            .filter(|link| Some(&link.page_id) == ancestor.page_id.as_ref())
        {
            let via = Via {
                path: ancestor.path.clone(),
                title: ancestor.title.clone(),
            };
            links.push(LinkEntry::of(link.clone(), Some(via)));
        }
    }
    Ok(Json(PageLinks {
        available: state.links.is_some(),
        links,
    }))
}

pub async fn create(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<PageQuery>,
    Json(settings): Json<LinkSettings>,
) -> Result<Json<Issued>, ApiError> {
    let links = links_on(&state)?;
    let vault = owned(&state, &session, &vault_id).await?;
    let level = settings
        .level
        .as_deref()
        .map(|level| LinkLevel::parse(level).ok_or(DirectoryError::InvalidLinkLevel))
        .transpose()?
        .unwrap_or(LinkLevel::Read);
    let link_change = change_of(Some(&links), &settings).await?;
    let path = note(&query.path)?;
    let actor = Actor::new(&session.user.name, ActorKind::Sync);
    let page = change(&state, &session, &vault, move |vault| {
        vault.assign_page_id(&path, &actor)?;
        shares::page_at(vault, &path)
    })
    .await?;
    let page_id = page.page_id.clone().unwrap_or_default();
    let directory = Arc::clone(&state.directory);
    let issuing = Arc::clone(&links);
    let new = NewLink {
        level,
        slug: settings.slug.clone().unwrap_or_else(|| page.title.clone()),
        change: link_change,
    };
    let (link, code) = blocking(move || {
        directory.check_signed_in(&session)?;
        let made = directory.create_link(&issuing.key, &vault_id, &page_id, &new)?;
        directory.set_page_found(&vault_id, &page_id, Some((&page.path, &page.title)))?;
        Ok(made)
    })
    .await?;
    tracing::info!(link = %link.link_id, level = %link.level, "Public link made");
    let url = links.address(&link.slug, &code);
    Ok(Json(Issued {
        link: LinkEntry::of(link, None),
        url: Some(url),
    }))
}

pub async fn update(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<LinkQuery>,
    Json(settings): Json<LinkSettings>,
) -> Result<Json<Issued>, ApiError> {
    owned(&state, &session, &vault_id).await?;
    note(&query.path)?;
    let links = state.links.clone();
    let change = change_of(links.as_deref(), &settings).await?;
    let issuing = match settings.new_code {
        true => Some(links_on(&state)?),
        false => None,
    };
    let directory = Arc::clone(&state.directory);
    let (link, url) = blocking(move || {
        // Hashing a password may have waited its turn.
        directory.check_signed_in(&session)?;
        let link = directory.change_link(&vault_id, &query.id, &change)?;
        match issuing {
            Some(links) => {
                let (link, code) = directory.new_link_code(&links.key, &vault_id, &link.link_id)?;
                let url = links.address(&link.slug, &code);
                Ok((link, Some(url)))
            }
            None => Ok((link, None)),
        }
    })
    .await?;
    Ok(Json(Issued {
        link: LinkEntry::of(link, None),
        url,
    }))
}

pub async fn revoke(
    State(state): State<AppState>,
    Extension(session): Extension<DeviceSession>,
    Path(vault_id): Path<String>,
    Query(query): Query<LinkQuery>,
) -> Result<StatusCode, ApiError> {
    owned(&state, &session, &vault_id).await?;
    note(&query.path)?;
    let directory = Arc::clone(&state.directory);
    blocking(move || Ok(directory.revoke_link(&vault_id, &query.id)?)).await?;
    tracing::info!("Public link revoked");
    Ok(StatusCode::NO_CONTENT)
}
