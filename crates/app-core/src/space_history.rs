// A Recent Changes entry's own diff (docs/06 §8, Activity), from the space's Git history on
// the server: the page at the change's commit and as it was before it. The server keeps
// every version, so this works for changes synced in before this device kept any.

use serde::{Deserialize, Serialize};
use vault_core::{ErrorCode, VaultPath, line_diff};

use crate::account_commands::segment;
use crate::commands::{CommandError, CommandResult, DiffLineView, hunk_views};
use crate::server_api::{ApiError, ServerApi};
use crate::server_link::Session;
use crate::space_commands::space_failed;

// `GET .../history`, as far as needed here.
#[derive(Deserialize)]
struct HistoryPage {
    entries: Vec<HistoryEntry>,
}

#[derive(Deserialize)]
struct HistoryEntry {
    commit: String,
    // `null` where that commit deleted the page.
    hash: Option<String>,
}

// The page before and at a change, `None` where it wasn't there (made or deleted by it),
// and the lines the change removed and added.
#[derive(Debug, Serialize)]
pub struct ChangeVersions {
    pub before: Option<String>,
    pub after: Option<String>,
    pub hunks: Vec<Vec<DiffLineView>>,
}

// The page at `path` in the vault `vault_id` before and at `commit`.
pub async fn change_versions(
    api: &ServerApi,
    session: &Session,
    vault_id: &str,
    path: &VaultPath,
    commit: &str,
) -> CommandResult<ChangeVersions> {
    if !path.is_note() {
        return Err(CommandError::new(
            ErrorCode::NotText,
            "This change is to a file, not a page, so there are no lines to compare.",
        ));
    }
    let vault = format!("/api/v1/vaults/{}", segment(vault_id));
    let (at, commit) = (segment(path.as_str()), segment(commit));
    let after = format!("{vault}/history/blob?path={at}&commit={commit}");
    let older = format!("{vault}/history?path={at}&before={commit}");
    let (after, older) = tokio::join!(
        blob(api, session, &after),
        api.get::<HistoryPage>(session, &older),
    );
    let before = match older.map_err(space_failed)?.entries.into_iter().next() {
        Some(HistoryEntry {
            commit,
            hash: Some(_),
        }) => {
            let route = format!("{vault}/history/blob?path={at}&commit={}", segment(&commit));
            blob(api, session, &route).await?
        }
        // Made by this change, or anew after a delete.
        _ => None,
    };
    let after = after?;
    let hunks = line_diff(
        before.as_deref().unwrap_or_default(),
        after.as_deref().unwrap_or_default(),
    );
    Ok(ChangeVersions {
        before,
        after,
        hunks: hunk_views(hunks),
    })
}

// A version's text, `None` where the page wasn't there.
async fn blob(api: &ServerApi, session: &Session, route: &str) -> CommandResult<Option<String>> {
    match api.get_bytes(session, route).await {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).replace("\r\n", "\n"))),
        Err(ApiError::Code(ErrorCode::NotFound, _)) => Ok(None),
        Err(error) => Err(space_failed(error)),
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::extract::Query;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use axum::routing::get;
    use serde_json::json;

    use super::*;
    use crate::server_api::tests::{serve, session};

    #[derive(Deserialize)]
    struct Asked {
        commit: Option<String>,
        before: Option<String>,
    }

    // A server whose `plan.md` was made at `c1`, edited at `c2`, deleted at `c3`.
    async fn history() -> String {
        let app = Router::new()
            .route(
                "/api/v1/vaults/{id}/history",
                get(|Query(asked): Query<Asked>| async move {
                    let (c1, c2) = (
                        json!({ "commit": "c1", "hash": "h1" }),
                        json!({ "commit": "c2", "hash": "h2" }),
                    );
                    let entries = match asked.before.as_deref() {
                        Some("c3") => json!([c2, c1]),
                        Some("c2") => json!([c1]),
                        _ => json!([]),
                    };
                    axum::Json(json!({ "entries": entries, "next_before": null }))
                }),
            )
            .route(
                "/api/v1/vaults/{id}/history/blob",
                get(|Query(asked): Query<Asked>| async move {
                    match asked.commit.as_deref() {
                        Some("c1") => "Plan\n".into_response(),
                        Some("c2") => "Plan\r\nSteps\r\n".into_response(),
                        _ => {
                            let body = json!({ "code": "NOT_FOUND" });
                            (StatusCode::NOT_FOUND, axum::Json(body)).into_response()
                        }
                    }
                }),
            );
        serve(app).await.0
    }

    async fn versions(url: &str, path: &str, commit: &str) -> CommandResult<ChangeVersions> {
        let path = VaultPath::parse(path).unwrap();
        change_versions(&ServerApi::new(), &session(url), "s-team", &path, commit).await
    }

    fn shape(versions: &ChangeVersions) -> serde_json::Value {
        serde_json::to_value(versions).unwrap()
    }

    #[tokio::test]
    async fn an_edit_shows_the_lines_it_added() {
        let url = history().await;
        let edit = versions(&url, "plan.md", "c2").await.unwrap();
        assert_eq!(edit.before.as_deref(), Some("Plan\n"));
        assert_eq!(edit.after.as_deref(), Some("Plan\nSteps\n"));
        let added: Vec<_> = shape(&edit)["hunks"][0]
            .as_array()
            .unwrap()
            .iter()
            .filter(|line| line["kind"] == "added")
            .map(|line| line["text"].clone())
            .collect();
        assert_eq!(added, [json!("Steps")]);
    }

    #[tokio::test]
    async fn a_page_made_or_deleted_has_no_version_on_that_side() {
        let url = history().await;
        let made = versions(&url, "plan.md", "c1").await.unwrap();
        assert_eq!((made.before, made.after.as_deref()), (None, Some("Plan\n")));
        let deleted = versions(&url, "plan.md", "c3").await.unwrap();
        assert_eq!(
            (deleted.before.as_deref(), deleted.after.as_deref()),
            (Some("Plan\nSteps\n"), None)
        );
        assert!(
            shape(&deleted)["hunks"][0]
                .as_array()
                .unwrap()
                .iter()
                .all(|line| line["kind"] == "removed")
        );
    }

    #[tokio::test]
    async fn a_file_has_no_lines_to_compare() {
        let url = history().await;
        let refused = versions(&url, ".attachments/a.png", "c1")
            .await
            .unwrap_err();
        assert_eq!(serde_json::to_value(refused).unwrap()["code"], "NOT_TEXT");
    }
}
