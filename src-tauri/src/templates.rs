// New from template and Today (docs/03 §4 item 7), through `vault-core`'s one implementation.
// Both make their page as captures do: on the Server side while it is open, else Local.
// Placeholders take the configured time zone's date and time (docs/02 §3).

use cortex_mcp::{Clock, SystemClock};
use serde::Serialize;
use tauri::State;
use vault_core::VaultPath;

use crate::AppState;
use crate::commands::{CommandResult, human, page_title};
use crate::sides::{Side, Sides};

// A page just made, as the webview names it.
#[derive(Debug, Serialize)]
pub struct NewPage {
    path: String,
    title: String,
}

// Makes a top-level page titled `title` ("Untitled" when blank) from the template at
// `template`, which may be on either side.
pub(crate) async fn new_from_template_on(
    sides: &Sides,
    template: String,
    title: String,
) -> CommandResult<NewPage> {
    let (template_side, template) = Side::of(&template);
    let template = VaultPath::parse(template)?;
    let text = sides
        .get(&template_side)
        .run(move |vault| vault.template_text(&template))
        .await??;
    let side = sides.creating_side().await;
    let title = page_title(&title);
    let now = SystemClock.now();
    let path = {
        let title = title.clone();
        sides
            .get(&side)
            .run(move |vault| {
                vault.create_from_template(&text, "", &title, now.local_time(), &human())
            })
            .await??
            .0
    };
    Ok(NewPage {
        path: side.qualify(path.as_str()),
        title,
    })
}

// Today's inbox page, made now if needed; resolves to its path.
pub(crate) async fn open_today_on(sides: &Sides) -> CommandResult<String> {
    let side = sides.creating_side().await;
    let now = SystemClock.now();
    let path = sides
        .get(&side)
        .run(move |vault| vault.open_today(now.local_time(), &human()))
        .await??;
    Ok(side.qualify(path.as_str()))
}

#[tauri::command]
pub async fn new_from_template(
    state: State<'_, AppState>,
    template: String,
    title: String,
) -> CommandResult<NewPage> {
    new_from_template_on(&state.sides, template, title).await
}

#[tauri::command]
pub async fn open_today(state: State<'_, AppState>) -> CommandResult<String> {
    open_today_on(&state.sides).await
}

#[cfg(test)]
mod tests {
    use vault_core::{Actor, ActorKind, ErrorCode, Vault, VaultService};

    use super::*;
    use crate::capture::capture_on_device;

    fn opened(dir: &tempfile::TempDir, name: &str) -> VaultService {
        let root = dir.path().join(name);
        std::fs::create_dir(&root).unwrap();
        let cache = dir.path().join(format!("{name}-cache"));
        VaultService::start(Some(Vault::open(&root, &cache).unwrap())).unwrap()
    }

    async fn put(service: &VaultService, path: &str, text: &'static str) {
        let path = VaultPath::parse(path).unwrap();
        let me = Actor::new("local", ActorKind::Human);
        service
            .run(move |vault| vault.save(&path, text.as_bytes(), None, &me))
            .await
            .unwrap()
            .unwrap();
    }

    async fn text(service: &VaultService, path: &str) -> String {
        let path = VaultPath::parse(path).unwrap();
        let (bytes, _) = service
            .run(move |vault| vault.read(&path))
            .await
            .unwrap()
            .unwrap();
        String::from_utf8(bytes).unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_local_template_makes_a_server_page_while_the_server_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), opened(&dir, "server")).unwrap();
        put(
            &sides.local,
            "templates/meeting.md",
            "# {{title}} on {{date}}\n",
        )
        .await;
        let made = new_from_template_on(&sides, "templates/meeting.md".into(), " Sync ".into())
            .await
            .unwrap();
        assert_eq!(
            (made.path.as_str(), made.title.as_str()),
            ("server:sync.md", "Sync")
        );
        let today = SystemClock.now().date;
        assert!(
            text(&sides.server, "sync.md")
                .await
                .ends_with(&format!("# Sync on {today}\n"))
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_blank_title_is_untitled_and_only_templates_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), VaultService::start(None).unwrap()).unwrap();
        put(&sides.local, "templates/a.md", "{{title}}\n").await;
        let made = new_from_template_on(&sides, "templates/a.md".into(), "".into())
            .await
            .unwrap();
        assert_eq!(made.path, "untitled.md");
        put(&sides.local, "plan.md", "Plan\n").await;
        let refused = new_from_template_on(&sides, "plan.md".into(), "X".into()).await;
        assert_eq!(refused.unwrap_err().code(), ErrorCode::PathInvalid);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn today_and_capture_share_one_page_in_either_order() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), VaultService::start(None).unwrap()).unwrap();
        put(
            &sides.local,
            "templates/daily.md",
            "---\ntype: daily\n---\n## Log\n",
        )
        .await;
        let today = open_today_on(&sides).await.unwrap();
        let captured = capture_on_device(&sides, "Idea".into(), None)
            .await
            .unwrap();
        assert_eq!(today, captured);
        let page = text(&sides.local, &today).await;
        assert!(
            page.contains("type: daily\n") && page.contains("## Log\n- "),
            "{page}"
        );
        assert!(page.ends_with(" Idea\n"));
        assert_eq!(open_today_on(&sides).await.unwrap(), today);
        assert_eq!(text(&sides.local, &today).await, page);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn today_is_on_the_server_while_it_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), opened(&dir, "server")).unwrap();
        let path = open_today_on(&sides).await.unwrap();
        let (side, plain) = Side::of(&path);
        assert_eq!(side, Side::Server);
        assert!(text(&sides.server, plain).await.contains("type: inbox\n"));
    }
}
