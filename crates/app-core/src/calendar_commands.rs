// Shared calendars (docs/agent/shared-calendars-plan.md): a calendar is a page with
// `calendar: true` and a `color` swatch, and its dated sub-pages are its events. Calendars
// are listed over every open side with what the user may do there, made like any page, and
// their activity read from the server's recent changes under the page.

use serde::Serialize;
use serde_json::{Map as JsonMap, Value as JsonValue};
use vault_core::ErrorCode;

use crate::App;
use crate::account_commands::{checked_name, session};
use crate::commands::{CommandError, CommandResult, each_side, side_note};
use crate::share_commands::own_vault;
use crate::sides::Side;
use crate::space_commands::{SpaceChange, recent_changes};
use crate::spaces::{SharedPage, Space};

// The swatches a calendar's `color` names, stored by name.
pub const CALENDAR_COLORS: [&str; 8] = [
    "red", "orange", "amber", "green", "teal", "blue", "violet", "pink",
];

const NOT_A_COLOR: &str = "Choose one of the calendar colours.";
const UNNAMED: &str = "Name the calendar.";
const LOCAL_ACTIVITY: &str = "Activity shows once the calendar is on Server.";
const NOT_HERE: &str = "That calendar isn’t on this device anymore.";

// What the user may do with a calendar's events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CalendarLevel {
    Owner,
    Edit,
    Comment,
    View,
}

// A calendar as the Calendar lists it; `path` as the webview names it, `color` None when
// the page names no known swatch, `shared` when anyone else sees it.
#[derive(Debug, Serialize)]
pub struct CalendarEntry {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub side: Side,
    pub shared: bool,
    pub level: CalendarLevel,
}

fn is_color(name: &str) -> bool {
    CALENDAR_COLORS.contains(&name)
}

// The user's level on every calendar of `side`, from the space it is (as listed) or the
// level of the share it is: an archived space, or one no longer listed, is only viewed.
fn level_of(side: &Side, space: Option<&Space>, share: Option<&str>) -> CalendarLevel {
    match side {
        Side::Local | Side::Server => CalendarLevel::Owner,
        Side::Space(_) => match space {
            Some(space) if space.owned() && space.writable() => CalendarLevel::Owner,
            Some(space) if space.writable() => CalendarLevel::Edit,
            _ => CalendarLevel::View,
        },
        Side::Shared(_) => match share {
            Some("edit") => CalendarLevel::Edit,
            Some("comment") => CalendarLevel::Comment,
            _ => CalendarLevel::View,
        },
    }
}

fn level_on(state: &App, side: &Side) -> CalendarLevel {
    let (space, share) = match side {
        Side::Space(slug) => (state.spaces.space(slug), None),
        Side::Shared(slug) => {
            let mut roots = state.spaces.shared().into_iter();
            let root = roots.find(|root| root.slug == *slug);
            (None, root.map(|root| root.level))
        }
        Side::Local | Side::Server => (None, None),
    };
    level_of(side, space.as_ref(), share.as_deref())
}

// Whether the Server page `path` (as the webview names it), or a page above it, is shared.
fn under_shared(path: &str, shared: &[SharedPage]) -> bool {
    shared.iter().any(|page| {
        let folder = page.path.strip_suffix(".md").unwrap_or(&page.path);
        page.path == path
            || path
                .strip_prefix(folder)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

impl App {
    // Every calendar on every open side: Local, Server, then each space and share root, each
    // side's by path.
    pub async fn calendars(&self) -> CommandResult<Vec<CalendarEntry>> {
        let found = each_side(&self.sides, |vault| vault.calendars()).await?;
        let shared = self.spaces.shared_pages();
        let mut calendars = Vec::new();
        for (side, pages) in found {
            let level = level_on(self, &side);
            for page in pages? {
                let path = side.qualify(&page.path);
                let is_shared = match side {
                    Side::Local => false,
                    Side::Server => under_shared(&path, &shared),
                    Side::Space(_) | Side::Shared(_) => true,
                };
                calendars.push(CalendarEntry {
                    path,
                    title: page.title,
                    icon: page.icon,
                    color: page.color.filter(|color| is_color(color)),
                    side: side.clone(),
                    shared: is_shared,
                    level,
                });
            }
        }
        Ok(calendars)
    }

    // A new calendar page titled `title` in swatch `color`, inside `parent` (as the webview
    // names it) or else at the top of `side`; its path.
    pub async fn create_calendar(
        &self,
        title: String,
        color: String,
        side: Side,
        parent: Option<String>,
    ) -> CommandResult<String> {
        let title = checked_name(&title, UNNAMED)?;
        if !is_color(&color) {
            return Err(CommandError::new(ErrorCode::PathInvalid, NOT_A_COLOR));
        }
        let mut properties = JsonMap::new();
        properties.insert("calendar".to_owned(), JsonValue::Bool(true));
        properties.insert("color".to_owned(), color.into());
        let created = match parent {
            Some(parent) => {
                self.create_sub_page(parent, title, Some(properties))
                    .await?
            }
            None => {
                self.create_note(Some(title), Some(properties), Some(side))
                    .await?
            }
        };
        Ok(created.path)
    }

    // The 50 newest changes to the page at `path` and the pages below it (a calendar and its
    // events), before the commit `before` when given, from the server: NOT_SYNCED on Local.
    pub async fn calendar_changes(
        &self,
        path: String,
        before: Option<String>,
    ) -> CommandResult<Vec<SpaceChange>> {
        let (side, page) = side_note(&path)?;
        let (session, vault_id) = match &side {
            Side::Local => {
                return Err(CommandError::new(ErrorCode::NotSynced, LOCAL_ACTIVITY));
            }
            Side::Server => own_vault(self).await?,
            Side::Space(_) | Side::Shared(_) => {
                let vault_id = self
                    .spaces
                    .vault_of(&side)
                    .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NOT_HERE))?;
                (session(&self.server).await?, vault_id)
            }
        };
        let server = (self.server.api(), &session);
        recent_changes(server, (&vault_id, &side), Some(&page), before.as_deref()).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::extract::{Path, RawQuery};
    use axum::routing::get;
    use serde_json::json;
    use vault_core::VaultPath;

    use super::*;
    use crate::lock;
    use crate::server_api::ServerApi;
    use crate::server_api::tests::{serve, session};

    fn space(role: &str, archived: bool) -> Space {
        Space {
            slug: "team".to_owned(),
            name: "Team".to_owned(),
            role: role.to_owned(),
            agents: "read_write".to_owned(),
            archived,
            members: 3,
            repos: Vec::new(),
        }
    }

    #[test]
    fn the_level_follows_the_side_the_space_role_and_the_share() {
        use CalendarLevel::{Comment, Edit, Owner, View};
        let team = Side::Space("team".to_owned());
        let plan = Side::Shared("plan".to_owned());
        assert_eq!(level_of(&Side::Local, None, None), Owner);
        assert_eq!(level_of(&Side::Server, None, None), Owner);
        let in_space = |role, archived| level_of(&team, Some(&space(role, archived)), None);
        assert_eq!(in_space("owner", false), Owner);
        assert_eq!(in_space("editor", false), Edit);
        assert_eq!(in_space("viewer", false), View);
        assert_eq!(in_space("owner", true), View);
        assert_eq!(level_of(&team, None, None), View);
        assert_eq!(level_of(&plan, None, Some("edit")), Edit);
        assert_eq!(level_of(&plan, None, Some("comment")), Comment);
        assert_eq!(level_of(&plan, None, Some("view")), View);
        assert_eq!(level_of(&plan, None, None), View);
    }

    #[tokio::test]
    async fn changes_under_a_page_ask_for_it_and_come_back_named_on_its_side() {
        let heard: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let into = Arc::clone(&heard);
        let changes = get(
            move |Path(vault): Path<String>, RawQuery(query): RawQuery| async move {
                lock(&into).push((vault, query.unwrap_or_default()));
                axum::Json(json!([{
                    "commit": "abc", "at": 1700000000, "path": "family/dinner.md",
                    "user": "jo", "name": "Jo", "actor": "human",
                }]))
            },
        );
        let app = Router::new().route("/api/v1/vaults/{vault}/changes", changes);
        let url = serve(app).await.0;
        let (api, session) = (ServerApi::new(), session(&url));
        let page = VaultPath::parse("family.md").unwrap();
        let shared = Side::Shared("family".to_owned());
        let found = recent_changes((&api, &session), ("p-0123", &shared), Some(&page), None)
            .await
            .unwrap();
        let shape = serde_json::to_value(found).unwrap();
        assert_eq!(shape[0]["path"], "shared:family:family/dinner.md");
        assert_eq!(shape[0]["name"], "Jo");
        let server = Side::Server;
        recent_changes(
            (&api, &session),
            ("u-alice", &server),
            Some(&page),
            Some("abc"),
        )
        .await
        .unwrap();
        let space = Side::Space("team".to_owned());
        recent_changes((&api, &session), ("s-team", &space), None, None)
            .await
            .unwrap();
        assert_eq!(
            *lock(&heard),
            [
                ("p-0123".to_owned(), "under=family%2Emd".to_owned()),
                (
                    "u-alice".to_owned(),
                    "under=family%2Emd&before=abc".to_owned()
                ),
                ("s-team".to_owned(), String::new()),
            ]
        );
    }

    fn shared(path: &str) -> SharedPage {
        SharedPage {
            path: path.to_owned(),
            people: 1,
            links: 0,
        }
    }

    #[test]
    fn a_server_calendar_is_shared_when_it_or_a_page_above_is() {
        let pages = [shared("server:family.md"), shared("server:work/team.md")];
        assert!(under_shared("server:family.md", &pages));
        assert!(under_shared("server:family/kids.md", &pages));
        assert!(under_shared("server:work/team/rota.md", &pages));
        assert!(!under_shared("server:work.md", &pages));
        assert!(!under_shared("server:family2.md", &pages));
        assert!(!under_shared("server:familyish/x.md", &pages));
        assert!(!under_shared("server:family.md", &[]));
    }

    #[test]
    fn only_the_eight_swatches_are_colours() {
        for color in CALENDAR_COLORS {
            assert!(is_color(color));
        }
        for other in ["", "Red", "stone", "#ff0000", "red "] {
            assert!(!is_color(other), "{other}");
        }
    }
}
