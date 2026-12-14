// Shared spaces (docs/06 §2, §6, §8): making one, its members and their roles, Make into a
// space… and Move back to personal (which archives it), and its Recent changes. Moves report
// their progress as `make-space-progress` events.

use std::sync::Arc;

use crate::api::app::{BridgeError, CortexApp};
use crate::api::sharing::SentInvite;
use crate::core_calls::{ListedChange, ListedDiff, ListedInvite, ListedMember, on_runtime, typed};

// A space as listed: `role` owner, editor or viewer; `agents` read_write, read_only or none;
// `repos` its linked GitHub repositories, `owner/name`, in link order.
pub struct SpaceInfo {
    pub slug: String,
    pub name: String,
    pub role: String,
    pub agents: String,
    pub archived: bool,
    pub members: u32,
    pub repos: Vec<String>,
}

// `role` owner, editor or viewer; `guest` when they have no full account.
pub struct SpaceMember {
    pub user: String,
    pub name: String,
    pub email: String,
    pub role: String,
    pub guest: bool,
}

// A member just added; `invite` when the email had no account, which made a guest.
pub struct AddedMember {
    pub member: SpaceMember,
    pub invite: Option<SentInvite>,
}

// One version in a space's Recent changes: `at` in unix seconds, `name` who made it, `actor`
// human, agent or sync, `path` as the app names it.
pub struct SpaceChange {
    pub commit: String,
    pub at: i64,
    pub path: String,
    pub user: String,
    pub name: String,
    pub actor: String,
}

// A line of a change's diff: `kind` same, removed or added.
pub struct DiffLine {
    pub kind: String,
    pub text: String,
}

// What a change did to its page: `made` when it created it, `deleted` when it removed it, and
// the hunks of lines between.
pub struct ChangeDiff {
    pub made: bool,
    pub deleted: bool,
    pub hunks: Vec<Vec<DiffLine>>,
}

// Another member editing a page: `user` their id, `name` as others see it.
pub struct PageEditor {
    pub user: String,
    pub name: String,
}

// Who else is editing a space page, its path as the app names it (docs/06 §8, Presence).
// Later changes come as `presence` events, `{ slug, path, users: [{ user, name }] }`.
pub struct PageEditing {
    pub path: String,
    pub editors: Vec<PageEditor>,
}

fn space(space: app_core::spaces::Space) -> SpaceInfo {
    SpaceInfo {
        slug: space.slug,
        name: space.name,
        role: space.role,
        agents: space.agents,
        archived: space.archived,
        members: space.members,
        repos: space.repos,
    }
}

fn member(member: ListedMember) -> SpaceMember {
    SpaceMember {
        user: member.user,
        name: member.name,
        email: member.email,
        role: member.role,
        guest: member.guest,
    }
}

impl CortexApp {
    // The spaces as last listed by the server.
    #[flutter_rust_bridge::frb(sync)]
    pub fn spaces(&self) -> Vec<SpaceInfo> {
        self.app.list_spaces().into_iter().map(space).collect()
    }

    // Makes a space owned by this user and opens it here.
    pub async fn create_space(&self, name: String) -> Result<SpaceInfo, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(space(app.create_space(name).await?)) }).await
    }

    pub async fn space_members(&self, slug: String) -> Result<Vec<SpaceMember>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let members: Vec<ListedMember> = typed(app.space_members(slug).await?)?;
            Ok(members.into_iter().map(member).collect())
        })
        .await
    }

    // Adds a server user `user`, or anyone by `email` (a new guest named `name`), as an
    // `editor` or `viewer`.
    pub async fn add_space_member(
        &self,
        slug: String,
        user: Option<String>,
        email: Option<String>,
        name: Option<String>,
        role: String,
    ) -> Result<AddedMember, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let added = app.add_space_member(slug, user, email, name, role).await?;
            let value = serde_json::to_value(added).map_err(BridgeError::internal)?;
            let listed: ListedMember = typed(&value["member"])?;
            let invite: Option<ListedInvite> = typed(&value["invite"])?;
            Ok(AddedMember {
                member: member(listed),
                invite: invite.map(|invite| SentInvite {
                    link: invite.link,
                    emailed: invite.emailed,
                }),
            })
        })
        .await
    }

    pub async fn set_space_role(
        &self,
        slug: String,
        user: String,
        role: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.set_space_role(slug, user, role).await?) }).await
    }

    pub async fn remove_space_member(&self, slug: String, user: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.remove_space_member(slug, user).await?) }).await
    }

    // Renames the space; its slug, and so its links, stay.
    pub async fn rename_space(&self, slug: String, name: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.rename_space(slug, name).await?) }).await
    }

    // What members' agents may do in the space: `read_write`, `read_only` or `none`.
    pub async fn set_space_agents(&self, slug: String, agents: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.set_space_agents(slug, agents).await?) }).await
    }

    // Makes the member `user` the space's owner; this user stays on as an editor.
    pub async fn transfer_space(&self, slug: String, user: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.transfer_space(slug, user).await?) }).await
    }

    // Deletes the space for every member; it then closes here.
    pub async fn delete_space(&self, slug: String) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.delete_space(slug).await?) }).await
    }

    // Makes the Server page at `path` and its sub-pages into a new space named `name`.
    pub async fn make_space(&self, path: String, name: String) -> Result<SpaceInfo, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(space(app.make_space(path, name).await?)) }).await
    }

    // Copies the space under a new Server page, then archives it; that page's path.
    pub async fn space_to_personal(&self, slug: String) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.space_to_personal(slug).await?) }).await
    }

    // The space or shared page this device is editing, as the app names it, or None when
    // it edits none; its other members see it while the heartbeat lasts.
    #[flutter_rust_bridge::frb(sync)]
    pub fn set_editing(&self, path: Option<String>) {
        self.app.set_editing(path);
    }

    // Who else is editing which pages of the space now, for a first look.
    #[flutter_rust_bridge::frb(sync)]
    pub fn space_presence(&self, slug: String) -> Vec<PageEditing> {
        self.app
            .space_presence(slug)
            .into_iter()
            .map(|page| PageEditing {
                path: page.path,
                editors: page
                    .users
                    .into_iter()
                    .map(|user| PageEditor {
                        user: user.user,
                        name: user.name,
                    })
                    .collect(),
            })
            .collect()
    }

    // The 50 newest changes in the space, before the commit `before` when given.
    pub async fn space_changes(
        &self,
        slug: String,
        before: Option<String>,
    ) -> Result<Vec<SpaceChange>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let changes: Vec<ListedChange> = typed(app.space_changes(slug, before).await?)?;
            Ok(changes
                .into_iter()
                .map(|change| SpaceChange {
                    commit: change.commit,
                    at: change.at,
                    path: change.path,
                    user: change.user,
                    name: change.name,
                    actor: change.actor,
                })
                .collect())
        })
        .await
    }

    // What the change at `commit` did to the space page at `path`.
    pub async fn space_change_diff(
        &self,
        path: String,
        commit: String,
    ) -> Result<ChangeDiff, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let diff: ListedDiff = typed(app.space_change_versions(path, commit).await?)?;
            Ok(ChangeDiff {
                made: diff.before.is_none(),
                deleted: diff.after.is_none(),
                hunks: diff
                    .hunks
                    .into_iter()
                    .map(|hunk| {
                        hunk.into_iter()
                            .map(|line| DiffLine {
                                kind: line.kind,
                                text: line.text,
                            })
                            .collect()
                    })
                    .collect(),
            })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::app::StartPaths;
    use crate::runtime::runtime;

    #[test]
    fn without_a_server_spaces_are_none_and_making_one_says_to_pair() {
        let dir = tempfile::tempdir().unwrap();
        let app = CortexApp::start(StartPaths {
            data_dir: dir.path().join("data").display().to_string(),
            cache_dir: dir.path().join("cache").display().to_string(),
            home: Some(dir.path().display().to_string()),
            default_vault: dir.path().join("CortexMD").display().to_string(),
            isolated: true,
        })
        .unwrap();
        assert!(app.spaces().is_empty());
        // Nothing to tell, and nobody else editing.
        app.set_editing(Some("space:team:plan.md".to_owned()));
        app.set_editing(None);
        assert!(app.space_presence("team".to_owned()).is_empty());
        let refused = runtime()
            .block_on(app.create_space("Team".to_owned()))
            .err()
            .unwrap();
        assert_eq!(refused.message, "Turn on Server and sign in first.");
        // A space this device doesn't have can't be changed.
        runtime().block_on(async {
            assert!(app.rename_space("team".into(), "Ops".into()).await.is_err());
            assert!(
                app.set_space_agents("team".into(), "none".into())
                    .await
                    .is_err()
            );
            assert!(
                app.transfer_space("team".into(), "bob".into())
                    .await
                    .is_err()
            );
            assert!(app.delete_space("team".into()).await.is_err());
        });
    }
}
