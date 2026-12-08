// Quick capture (docs/03 §5): a line appended to today's inbox note through
// `Vault::capture`, as `kb_capture` writes it, on the Server side while it is open (where
// it syncs), else Local. The mobile Capture tab and the Android Share sheet both land here.

use cortex_mcp::{Clock, SystemClock};
use vault_core::ErrorCode;

use crate::App;
use crate::commands::{CommandError, CommandResult, human};
use crate::sides::Sides;

// Captures `text`, with `source_url` linked after it; resolves to the inbox note's path as
// the webview names it.
pub(crate) async fn capture_on_device(
    sides: &Sides,
    text: String,
    source_url: Option<String>,
) -> CommandResult<String> {
    if text.trim().is_empty() {
        return Err(CommandError::new(
            ErrorCode::PathInvalid,
            "Type something to capture first.",
        ));
    }
    let side = sides.creating_side().await;
    let now = SystemClock.now();
    let path = sides
        .get(&side)
        .run(move |vault| vault.capture(&text, source_url.as_deref(), now.local_time(), &human()))
        .await??;
    Ok(side.qualify(path.as_str()))
}

// What a share captures: its text, and the link it carries. A bare link takes the shared
// page's title (`subject`) as its text; a link at the end of the text is split off. None
// when nothing was shared.
pub(crate) fn shared_capture(
    text: &str,
    subject: Option<&str>,
) -> Option<(String, Option<String>)> {
    let text = text.trim();
    let subject = subject.map(str::trim).filter(|subject| !subject.is_empty());
    let (before, last) = match text.rsplit_once(char::is_whitespace) {
        Some((before, last)) => (before.trim_end(), last),
        None => ("", text),
    };
    if is_web_link(last) {
        let words = if before.is_empty() {
            subject.unwrap_or(last)
        } else {
            before
        };
        return Some((words.to_owned(), Some(last.to_owned())));
    }
    match (text, subject) {
        ("", None) => None,
        ("", Some(subject)) => Some((subject.to_owned(), None)),
        (text, _) => Some((text.to_owned(), None)),
    }
}

// A share as Markdown for a page of its own or the end of one: its text, then the link it
// carries as `[source]`, as a capture writes it. None when nothing was shared.
pub fn shared_markdown(text: &str, subject: Option<&str>) -> Option<String> {
    let (words, link) = shared_capture(text, subject)?;
    // A parsed URL serializes with `<`, `>` and spaces percent-encoded, so it can't leave
    // the angle brackets.
    Some(match link.and_then(|link| url::Url::parse(&link).ok()) {
        Some(url) => format!("{words} ([source](<{url}>))"),
        None => words,
    })
}

fn is_web_link(word: &str) -> bool {
    url::Url::parse(word).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
}

impl App {
    pub async fn capture(&self, text: String) -> CommandResult<String> {
        capture_on_device(&self.sides, text, None).await
    }
}

#[cfg(test)]
mod tests {
    use vault_core::{Vault, VaultPath, VaultService};

    use super::*;
    use crate::sides::Side;

    fn opened(dir: &tempfile::TempDir, name: &str) -> VaultService {
        let root = dir.path().join(name);
        std::fs::create_dir(&root).unwrap();
        let cache = dir.path().join(format!("{name}-cache"));
        VaultService::start(Some(Vault::open(&root, &cache).unwrap())).unwrap()
    }

    async fn inbox_text(service: &VaultService, path: &str) -> String {
        let path = VaultPath::parse(path).unwrap();
        let (bytes, _) = service
            .run(move |vault| vault.read(&path))
            .await
            .unwrap()
            .unwrap();
        String::from_utf8(bytes).unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn without_a_server_captures_go_to_the_local_inbox() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), VaultService::start(None).unwrap()).unwrap();
        let link = Some("https://example.com/".to_owned());
        let path = capture_on_device(&sides, "A post".to_owned(), link)
            .await
            .unwrap();
        let today = SystemClock.now().date;
        assert_eq!(path, format!("inbox/{today}.md"));
        let text = inbox_text(&sides.local, &path).await;
        assert!(
            text.contains("A post ([source](<https://example.com/>))"),
            "{text}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_a_server_captures_go_to_its_inbox() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), opened(&dir, "server")).unwrap();
        let path = capture_on_device(&sides, "Idea".to_owned(), None)
            .await
            .unwrap();
        let (side, plain) = Side::of(&path);
        assert_eq!(side, Side::Server);
        assert!(inbox_text(&sides.server, plain).await.contains(" Idea\n"));
        assert!(
            sides
                .local
                .run(|vault| vault.notes())
                .await
                .unwrap()
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn blank_text_is_not_captured() {
        let dir = tempfile::tempdir().unwrap();
        let sides = Sides::new(opened(&dir, "local"), VaultService::start(None).unwrap()).unwrap();
        let refused = capture_on_device(&sides, " \n".to_owned(), None).await;
        assert_eq!(refused.unwrap_err().code(), ErrorCode::PathInvalid);
        assert!(
            sides
                .local
                .run(|vault| vault.notes())
                .await
                .unwrap()
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_no_vault_open_nothing_is_captured() {
        let sides = Sides::new(
            VaultService::start(None).unwrap(),
            VaultService::start(None).unwrap(),
        )
        .unwrap();
        let refused = capture_on_device(&sides, "Idea".to_owned(), None).await;
        assert_eq!(refused.unwrap_err().code(), ErrorCode::NoVault);
    }

    fn captured(text: &str, subject: Option<&str>) -> Option<(String, Option<String>)> {
        shared_capture(text, subject)
    }

    #[test]
    fn shared_text_is_captured_as_it_is() {
        assert_eq!(
            captured("  Buy oat milk ", None),
            Some(("Buy oat milk".to_owned(), None)),
        );
    }

    #[test]
    fn a_shared_link_takes_the_page_title() {
        assert_eq!(
            captured("https://example.com/post", Some(" A good post ")),
            Some((
                "A good post".to_owned(),
                Some("https://example.com/post".to_owned()),
            )),
        );
    }

    #[test]
    fn a_shared_link_without_a_title_is_its_own_text() {
        assert_eq!(
            captured("https://example.com/post", None),
            Some((
                "https://example.com/post".to_owned(),
                Some("https://example.com/post".to_owned()),
            )),
        );
    }

    #[test]
    fn a_link_ending_the_text_is_split_off() {
        assert_eq!(
            captured("Read later:\nhttps://example.com/a?b=1", Some("Ignored")),
            Some((
                "Read later:".to_owned(),
                Some("https://example.com/a?b=1".to_owned()),
            )),
        );
    }

    #[test]
    fn only_web_links_are_split_off() {
        assert_eq!(
            captured("Write to mailto:me@example.com", None),
            Some(("Write to mailto:me@example.com".to_owned(), None)),
        );
    }

    #[test]
    fn a_share_with_only_a_title_captures_the_title() {
        assert_eq!(
            captured("", Some("Meeting notes")),
            Some(("Meeting notes".to_owned(), None)),
        );
    }

    #[test]
    fn an_empty_share_captures_nothing() {
        assert_eq!(captured("  \n", None), None);
        assert_eq!(captured("", Some("  ")), None);
    }

    #[test]
    fn shared_markdown_links_the_source_after_the_words() {
        assert_eq!(
            shared_markdown("https://example.com/a b", Some("Post")).as_deref(),
            Some("https://example.com/a b"),
        );
        assert_eq!(
            shared_markdown("https://example.com/<x>", Some("Post")).as_deref(),
            Some("Post ([source](<https://example.com/%3Cx%3E>))"),
        );
        assert_eq!(
            shared_markdown("Just words", None).as_deref(),
            Some("Just words")
        );
        assert_eq!(shared_markdown(" ", None), None);
    }
}
