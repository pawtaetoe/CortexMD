// The Share dialog (docs/06 §10, Owner UI) over app-core's share and link commands, for the
// user's own Server pages. A link's full address is a secret: it reaches the window only when
// made or given a new code, and Copy reads the one this device kept. None is ever logged, so
// answers holding one are read without `typed`, whose failure log could quote it.

use std::sync::Arc;

use app_core::public_links::{LinkChanges, NewLinkSettings};
use serde_json::{Map, Value};

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::{
    ListedImpact, ListedInvite, ListedLink, ListedLinks, ListedPeers, ListedPerson, ListedShare,
    ListedShares, SharedBadge, on_runtime, typed,
};

// Someone the page is shared with directly; `guest` when they have no full account.
pub struct DirectAccess {
    pub user: String,
    pub name: String,
    pub email: String,
    pub level: String,
    pub guest: bool,
}

// Someone with access through a share on the page `via_path` above.
pub struct InheritedAccess {
    pub user: String,
    pub name: String,
    pub level: String,
    pub via_path: String,
    pub via_title: String,
}

// Everyone with access to a page; `page_id` None when it was never shared.
pub struct PageAccess {
    pub page_id: Option<String>,
    pub direct: Vec<DirectAccess>,
    pub inherited: Vec<InheritedAccess>,
}

// An invite made for an email with no account (a guest): its `cortexmd://join` link, and
// whether the server emailed it.
pub struct SentInvite {
    pub link: String,
    pub emailed: bool,
}

pub struct SharedWithPerson {
    pub access: DirectAccess,
    pub invite: Option<SentInvite>,
}

// Who would lose or gain access, and how many public links would stop, if a page moved.
pub struct AccessImpact {
    pub losing: Vec<String>,
    pub gaining: Vec<String>,
    pub links: u32,
}

// Someone to pick in a people picker: a peer, or a person on the server (`user` set when they
// have an account there).
pub struct PickPerson {
    pub name: String,
    pub email: String,
    pub user: Option<String>,
    pub peer: bool,
}

// A public link on the page, or on a page above it (`via_path`). `level` is read, comment or
// write; `scope` anyone or invited; `copyable` when this device kept its address.
pub struct PublicLink {
    pub id: String,
    pub level: String,
    pub slug: String,
    pub name: Option<String>,
    pub scope: String,
    pub show_preview: bool,
    pub password: bool,
    pub expires_at: Option<i64>,
    pub created_at: i64,
    pub active: bool,
    pub via_path: Option<String>,
    pub via_title: Option<String>,
    pub copyable: bool,
}

// A page's links; `available` false when the server serves no public links.
pub struct PageLinkList {
    pub available: bool,
    pub links: Vec<PublicLink>,
}

// A link with its full address, shown this once.
pub struct IssuedLink {
    pub link: PublicLink,
    pub url: String,
}

// A new link's settings: `level` read, comment or write; `scope` anyone or invited.
pub struct NewLink {
    pub level: String,
    pub scope: String,
    pub password: Option<String>,
    pub expires_at: Option<i64>,
}

// What to change on a link; each `set_*` with its value None clears that setting.
pub struct LinkChange {
    pub level: Option<String>,
    pub scope: Option<String>,
    pub slug: Option<String>,
    pub show_preview: Option<bool>,
    pub set_expiry: bool,
    pub expires_at: Option<i64>,
    pub set_name: bool,
    pub name: Option<String>,
    pub set_password: bool,
    pub password: Option<String>,
}

// One of the user's own pages with its own shares or links, for its badge.
pub struct SharedMark {
    pub path: String,
    pub people: u32,
    pub links: u32,
}

fn direct(share: ListedShare) -> DirectAccess {
    DirectAccess {
        user: share.user,
        name: share.name,
        email: share.email,
        level: share.level,
        guest: share.guest,
    }
}

fn sent(invite: ListedInvite) -> SentInvite {
    SentInvite {
        link: invite.link,
        emailed: invite.emailed,
    }
}

fn public(link: ListedLink) -> PublicLink {
    let (via_path, via_title) = match link.via {
        Some(via) => (Some(via.path), Some(via.title)),
        None => (None, None),
    };
    PublicLink {
        id: link.id,
        level: link.level,
        slug: link.slug,
        name: link.name,
        scope: link.scope,
        show_preview: link.show_preview,
        password: link.password,
        expires_at: link.expires_at,
        created_at: link.created_at,
        active: link.active,
        via_path,
        via_title,
        copyable: link.copyable,
    }
}

// An answer holding an address, read with nothing about it logged.
fn issued(answer: impl serde::Serialize) -> Result<IssuedLink, BridgeError> {
    let unread = || BridgeError::internal("A public link's answer didn't read.");
    let mut value = serde_json::to_value(answer).map_err(|_| unread())?;
    let url = value
        .get_mut("url")
        .and_then(|url| url.as_str().map(str::to_owned))
        .ok_or_else(unread)?;
    let link: ListedLink = value
        .get_mut("link")
        .map(Value::take)
        .and_then(|link| serde_json::from_value(link).ok())
        .ok_or_else(unread)?;
    Ok(IssuedLink {
        link: public(link),
        url,
    })
}

// The change as app-core takes it: absent fields stay, `null` clears.
fn changes(change: LinkChange) -> Result<LinkChanges, BridgeError> {
    let mut body = Map::new();
    let mut put = |key: &str, value: Value| body.insert(key.to_owned(), value);
    if let Some(level) = change.level {
        put("level", level.into());
    }
    if let Some(scope) = change.scope {
        put("scope", scope.into());
    }
    if let Some(slug) = change.slug {
        put("slug", slug.into());
    }
    if let Some(show) = change.show_preview {
        put("showPreview", show.into());
    }
    if change.set_expiry {
        put("expiresAt", change.expires_at.into());
    }
    if change.set_name {
        put("name", change.name.into());
    }
    if change.set_password {
        put("password", change.password.into());
    }
    // Read without `typed`: the body may hold a password.
    serde_json::from_value(Value::Object(body))
        .map_err(|_| BridgeError::internal("A link change didn't read."))
}

impl CortexApp {
    // Everyone with access to the page at `path`, directly or through a page above.
    pub async fn page_access(&self, path: String) -> Result<PageAccess, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let shares: ListedShares = typed(app.page_shares(path).await?)?;
            Ok(PageAccess {
                page_id: shares.page_id,
                direct: shares.direct.into_iter().map(direct).collect(),
                inherited: shares
                    .inherited
                    .into_iter()
                    .map(|share| InheritedAccess {
                        user: share.user,
                        name: share.name,
                        level: share.level,
                        via_path: share.via.path,
                        via_title: share.via.title,
                    })
                    .collect(),
            })
        })
        .await
    }

    // Shares the page with a server user `user`, or anyone by `email` (a new guest named
    // `name`), at `level` (view, comment or edit); sharing again changes the level.
    pub async fn share_page(
        &self,
        path: String,
        user: Option<String>,
        email: Option<String>,
        name: Option<String>,
        level: String,
    ) -> Result<SharedWithPerson, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let shared = app.share_page(path, user, email, name, level).await?;
            let value = serde_json::to_value(shared).map_err(BridgeError::internal)?;
            let share: ListedShare = typed(&value["share"])?;
            let invite: Option<ListedInvite> = typed(&value["invite"])?;
            Ok(SharedWithPerson {
                access: direct(share),
                invite: invite.map(sent),
            })
        })
        .await
    }

    pub async fn unshare_page(&self, path: String, user: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.unshare_page(path, user).await?) }).await
    }

    // What moving the page to `to` (its Server path after, or `local`) does to its access.
    pub async fn share_impact(
        &self,
        path: String,
        to: String,
    ) -> Result<AccessImpact, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let impact: ListedImpact = typed(app.share_impact(path, to).await?)?;
            Ok(AccessImpact {
                losing: impact.losing,
                gaining: impact.gaining,
                links: impact.links,
            })
        })
        .await
    }

    // The people a picker offers: Peers first, then, for the admin, the server's people who
    // aren't peers. Peers alone when the server's list can't be read.
    pub async fn people_to_pick(&self) -> Result<Vec<PickPerson>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let peers: ListedPeers = typed(app.peers_list().await?)?;
            let mut people: Vec<PickPerson> = peers
                .peers
                .into_iter()
                .map(|peer| PickPerson {
                    name: peer.name,
                    email: peer.email,
                    user: peer.user,
                    peer: true,
                })
                .collect();
            let admin = app
                .server_me()
                .await
                .ok()
                .and_then(|me| typed::<crate::core_calls::Me>(me).ok())
                .is_some_and(|me| me.admin);
            if admin && let Ok(found) = app.server_people().await {
                let listed: Vec<ListedPerson> = typed(found)?;
                for person in listed {
                    let known = people.iter().any(|picked| {
                        picked.email.eq_ignore_ascii_case(&person.email)
                            || picked.user.as_deref() == Some(person.user.as_str())
                    });
                    if !known {
                        people.push(PickPerson {
                            name: person.name,
                            email: person.email,
                            user: Some(person.user),
                            peer: false,
                        });
                    }
                }
            }
            Ok(people)
        })
        .await
    }

    // The links on the page at `path` and on the pages above it; never their addresses.
    pub async fn page_links(&self, path: String) -> Result<PageLinkList, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let links: ListedLinks = typed(app.page_links(path).await?)?;
            Ok(PageLinkList {
                available: links.available,
                links: links.links.into_iter().map(public).collect(),
            })
        })
        .await
    }

    // A new link on the page, with its full address, shown this once.
    pub async fn create_link(
        &self,
        path: String,
        link: NewLink,
    ) -> Result<IssuedLink, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let settings = NewLinkSettings {
                level: link.level,
                scope: link.scope,
                password: link.password,
                expires_at: link.expires_at,
                ..NewLinkSettings::default()
            };
            issued(app.create_link(path, settings).await?)
        })
        .await
    }

    // The address this device kept for link `id`, for Copy.
    pub async fn copy_link(&self, id: String) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.copy_link(id).await?) }).await
    }

    pub async fn update_link(
        &self,
        path: String,
        id: String,
        change: LinkChange,
    ) -> Result<PublicLink, BridgeError> {
        let app = Arc::clone(&self.app);
        let change = changes(change)?;
        on_runtime(async move {
            let link: ListedLink = typed(app.update_link(path, id, change).await?)?;
            Ok(public(link))
        })
        .await
    }

    // Replaces link `id`'s code, ending its old address; the new one is shown this once.
    pub async fn new_link_code(&self, path: String, id: String) -> Result<IssuedLink, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { issued(app.new_link_code(path, id).await?) }).await
    }

    pub async fn revoke_link(&self, path: String, id: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.revoke_link(path, id).await?) }).await
    }

    // The user's own pages with shares or links, as last listed, for their badges.
    #[flutter_rust_bridge::frb(sync)]
    pub fn shared_marks(&self) -> Vec<SharedMark> {
        self.app
            .shared_pages()
            .into_iter()
            .filter_map(|page| typed::<SharedBadge>(page).ok())
            .map(|page| SharedMark {
                path: page.path,
                people: page.people,
                links: page.links,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_issued_link_reads_its_address_and_settings() {
        let answer = serde_json::json!({
            "link": {
                "id": "00ff", "level": "read", "slug": "acme", "name": null, "scope": "anyone",
                "showPreview": false, "password": false, "expiresAt": null,
                "createdAt": 1_700_000_000, "active": true, "copyable": true,
            },
            "url": "https://notes.example.com/s/acme-k7Hq2mXa9P",
        });
        let made = issued(answer).unwrap();
        assert_eq!(made.url, "https://notes.example.com/s/acme-k7Hq2mXa9P");
        assert_eq!(made.link.slug, "acme");
        assert!(made.link.copyable);
        assert_eq!(made.link.via_path, None);
    }

    #[test]
    fn an_answer_without_an_address_fails_without_quoting_it() {
        let answer = serde_json::json!({ "link": { "id": 7 }, "url": "https://x.example/s/abc" });
        let Err(refused) = issued(answer) else {
            panic!("an answer without a link was read");
        };
        assert_eq!(refused.code, "INTERNAL");
        assert!(!refused.message.contains("x.example"));
    }

    #[test]
    fn a_change_sends_only_what_it_sets_and_null_to_clear() {
        let change = LinkChange {
            level: Some("comment".to_owned()),
            scope: None,
            slug: None,
            show_preview: None,
            set_expiry: true,
            expires_at: None,
            set_name: false,
            name: Some("ignored".to_owned()),
            set_password: true,
            password: Some("open sesame".to_owned()),
        };
        let sent = serde_json::to_value(changes(change).unwrap()).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({ "level": "comment", "expiresAt": null, "password": "open sesame" })
        );
    }
}
