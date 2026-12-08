// Who is editing which space page (docs/06 §8, Presence), advisory only. While the webview
// says a space page is being edited, a heartbeat goes to the server every 20 s, and it is
// cleared when editing stops or moves to another space. Other members' presence comes from
// the event stream and is kept per space for the webview's first look.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use vault_core::VaultPath;

use crate::account_commands::segment;
use crate::lock;
use crate::server_link::ServerLink;
use crate::sides::Side;
use crate::spaces::SpaceManager;

const HEARTBEAT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceUser {
    pub user: String,
    pub name: String,
}

// The server's `presence` event: who is editing `path` in the vault now.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PresenceEvent {
    pub vault_id: String,
    pub path: Option<String>,
    #[serde(default)]
    pub users: Vec<PresenceUser>,
}

// Who is editing a space page; `path` as the webview names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Editing {
    pub slug: String,
    pub path: String,
    pub users: Vec<PresenceUser>,
}

// A page's editors, for `space_presence`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PageEditors {
    pub path: String,
    pub users: Vec<PresenceUser>,
}

pub type PresenceNotify = Arc<dyn Fn(Editing) + Send + Sync>;

// The space page this device is editing.
type EditingHere = Option<(String, VaultPath)>;

pub struct Presence {
    link: Arc<ServerLink>,
    spaces: Arc<SpaceManager>,
    editing: watch::Sender<EditingHere>,
    // Other members' editing, by space slug, then by vault path.
    others: Mutex<BTreeMap<String, BTreeMap<String, Vec<PresenceUser>>>>,
    notify: PresenceNotify,
    stop: CancellationToken,
}

impl Presence {
    pub fn new(
        link: Arc<ServerLink>,
        spaces: Arc<SpaceManager>,
        notify: PresenceNotify,
    ) -> Arc<Self> {
        Arc::new(Self {
            link,
            spaces,
            editing: watch::Sender::new(None),
            others: Mutex::new(BTreeMap::new()),
            notify,
            stop: CancellationToken::new(),
        })
    }

    pub fn start(self: &Arc<Self>, runtime: &tokio::runtime::Handle) {
        runtime.spawn(Arc::clone(self).heartbeats());
    }

    #[cfg(test)]
    pub fn stop(&self) {
        self.stop.cancel();
    }

    // The page the webview is editing, as it names it; anything but a space page clears.
    pub fn set_editing(&self, path: Option<&str>) {
        let editing = path.and_then(|path| match Side::of(path) {
            (Side::Space(slug), rest) => VaultPath::parse(rest).ok().map(|path| (slug, path)),
            _ => None,
        });
        self.editing.send_if_modified(|now| {
            let changed = *now != editing;
            *now = editing;
            changed
        });
    }

    // Who else is editing pages of the space `slug`.
    pub fn of(&self, slug: &str) -> Vec<PageEditors> {
        let others = lock(&self.others);
        let Some(pages) = others.get(slug) else {
            return Vec::new();
        };
        let side = Side::Space(slug.to_owned());
        pages
            .iter()
            .map(|(path, users)| PageEditors {
                path: side.qualify(path),
                users: users.clone(),
            })
            .collect()
    }

    // A `presence` event from the server, about a space this device has.
    pub async fn heard(&self, event: PresenceEvent) {
        let (Some(slug), Some(path)) = (self.spaces.slug_of(&event.vault_id), event.path) else {
            return;
        };
        let me = self.link.settings().await.user;
        let users: Vec<PresenceUser> = event
            .users
            .into_iter()
            .filter(|user| Some(&user.user) != me.as_ref())
            .collect();
        {
            let mut others = lock(&self.others);
            let pages = others.entry(slug.clone()).or_default();
            if users.is_empty() {
                pages.remove(&path);
            } else {
                pages.insert(path.clone(), users.clone());
            }
        }
        let path = Side::Space(slug.clone()).qualify(&path);
        (self.notify)(Editing { slug, path, users });
    }

    // Sends what this device is editing when it changes, and again every `HEARTBEAT` while it
    // goes on; stopping, or moving to another space, clears it there.
    async fn heartbeats(self: Arc<Self>) {
        let mut watching = self.editing.subscribe();
        let mut sent: EditingHere = None;
        loop {
            let now = watching.borrow_and_update().clone();
            if let Some((slug, _)) = &sent
                && now.as_ref().is_none_or(|(other, _)| other != slug)
            {
                self.send(slug, None).await;
            }
            if let Some((slug, path)) = &now {
                self.send(slug, Some(path)).await;
            }
            sent = now;
            let beat = async {
                match sent {
                    Some(_) => tokio::time::sleep(HEARTBEAT).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = self.stop.cancelled() => return,
                changed = watching.changed() => if changed.is_err() { return },
                () = beat => {}
            }
        }
    }

    // `POST /api/v1/vaults/{id}/presence { path }`, best effort.
    async fn send(&self, slug: &str, path: Option<&VaultPath>) {
        let Some(vault_id) = self.spaces.vault_of(&Side::Space(slug.to_owned())) else {
            return;
        };
        let Some(Ok(session)) = self.link.session().await else {
            return;
        };
        let route = format!("/api/v1/vaults/{}/presence", segment(&vault_id));
        let body = serde_json::json!({ "path": path.map(VaultPath::as_str) });
        if let Err(error) = self
            .link
            .api()
            .post_done_with(&session, &route, &body)
            .await
        {
            eprintln!("Couldn't tell the server what is being edited: {error:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::spaces::tests::fake;
    use crate::sync_runner::tests::eventually;

    fn editors(heard: &Mutex<Vec<Editing>>) -> Vec<Editing> {
        lock(heard).clone()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn editing_a_space_page_is_sent_and_cleared() {
        let fake = fake(&[("team", "editor", false), ("board", "editor", false)]).await;
        fake.manager.refresh().await.unwrap();
        let presence = Presence::new(
            Arc::clone(&fake.link),
            Arc::clone(&fake.manager),
            Arc::new(|_| {}),
        );
        presence.start(&tokio::runtime::Handle::current());
        let sent = |count: usize| {
            let posted = Arc::clone(&fake.posted);
            async move || lock(&posted).len() >= count
        };

        // Pages of no space send nothing.
        presence.set_editing(Some("server:plan.md"));
        presence.set_editing(Some("space:team:plan.md"));
        eventually("the first presence", sent(1)).await;
        presence.set_editing(Some("space:board:list.md"));
        eventually("moving to another space", sent(3)).await;
        presence.set_editing(None);
        eventually("stopping", sent(4)).await;
        let posted = lock(&fake.posted).clone();
        let expected: [(&str, Value); 4] = [
            ("s-team", json!({ "path": "plan.md" })),
            ("s-team", json!({ "path": null })),
            ("s-board", json!({ "path": "list.md" })),
            ("s-board", json!({ "path": null })),
        ];
        let expected: Vec<(String, Value)> = expected
            .into_iter()
            .map(|(id, body)| (id.to_owned(), body))
            .collect();
        assert_eq!(posted, expected);
        presence.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn others_editing_reach_the_window_without_this_user() {
        let fake = fake(&[("team", "editor", false)]).await;
        fake.manager.refresh().await.unwrap();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let into = Arc::clone(&heard);
        let notify: PresenceNotify = Arc::new(move |editing| lock(&into).push(editing));
        let presence = Presence::new(Arc::clone(&fake.link), Arc::clone(&fake.manager), notify);
        let user = |user: &str| PresenceUser {
            user: user.to_owned(),
            name: user.to_uppercase(),
        };
        presence
            .heard(PresenceEvent {
                vault_id: "s-team".to_owned(),
                path: Some("plan.md".to_owned()),
                users: vec![user("alice"), user("bea")],
            })
            .await;
        // A vault that is no space here is ignored.
        presence
            .heard(PresenceEvent {
                vault_id: "u-alice".to_owned(),
                path: Some("plan.md".to_owned()),
                users: vec![user("bea")],
            })
            .await;
        let editing = Editing {
            slug: "team".to_owned(),
            path: "space:team:plan.md".to_owned(),
            users: vec![user("bea")],
        };
        assert_eq!(editors(&heard), [editing]);
        let page = PageEditors {
            path: "space:team:plan.md".to_owned(),
            users: vec![user("bea")],
        };
        assert_eq!(presence.of("team"), [page]);

        presence
            .heard(PresenceEvent {
                vault_id: "s-team".to_owned(),
                path: Some("plan.md".to_owned()),
                users: vec![],
            })
            .await;
        assert!(presence.of("team").is_empty());
        assert!(lock(&heard).last().unwrap().users.is_empty());
    }
}
