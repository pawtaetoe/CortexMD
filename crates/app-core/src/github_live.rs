// Branches and CI runs read straight from GitHub with the everyday token (space-repos plan,
// Phase C): never mirrored, so offline they fail rather than show something old. Each call
// builds its own clients, which lets a few comparisons run at once.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use github_sync::{
    ApiError, Branches, GitHubApi, RepoName, compare_branches, list_branches, list_runs,
};
use serde::Serialize;
use vault_core::ErrorCode;

use crate::App;
use crate::commands::{CommandError, CommandResult};
use crate::github::{ApiFactory, now};
use crate::github_commands::parse_repo;
use crate::lock;

// Branches compared with the default one, newest first; the rest show no counts.
const COMPARE_CAP: usize = 20;
// Comparisons and run lists in flight at once.
const WORKERS: usize = 4;
const NO_TOKEN: &str = "Add a GitHub token in Settings → Advanced to bring in issues.";

// `ahead` and `behind` count commits against the default branch; None when skipped or capped.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct BranchInfo {
    pub repo: String,
    pub name: String,
    pub sha: String,
    pub committed_at: String,
    pub protected: bool,
    pub is_default: bool,
    pub ahead: Option<i64>,
    pub behind: Option<i64>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct RunInfo {
    pub repo: String,
    pub id: i64,
    pub workflow: Option<String>,
    pub branch: Option<String>,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub created_at: String,
    pub duration_secs: Option<i64>,
    pub url: String,
}

// Why a live read failed: no client, or GitHub's answer.
#[derive(Debug)]
pub(crate) enum LiveFailure {
    Client(String),
    Api { error: ApiError, repo: RepoName },
}

// Makes a client with the token for each call; no `Debug`, so the token can't be printed.
pub(crate) struct Live {
    token: String,
    connect: ApiFactory,
}

impl Live {
    fn client(&self) -> Result<Box<dyn GitHubApi>, String> {
        (self.connect)(&self.token)
    }
}

// `branches`' reads of `repo`, with the first `COMPARE_CAP` against the default branch.
pub(crate) fn read_branches(
    connect: &(dyn Fn() -> Result<Box<dyn GitHubApi>, String> + Sync),
    now: i64,
    repo: &RepoName,
) -> Result<Vec<BranchInfo>, LiveFailure> {
    let api = connect().map_err(LiveFailure::Client)?;
    let failed = |error| LiveFailure::Api {
        error,
        repo: repo.clone(),
    };
    let Branches {
        default_branch,
        branches,
    } = list_branches(api.as_ref(), now, repo).map_err(failed)?;
    drop(api);
    let (default, others): (Vec<_>, Vec<_>) = branches
        .into_iter()
        .partition(|branch| branch.name == default_branch);
    let compared = bounded(
        &others[..others.len().min(COMPARE_CAP)],
        WORKERS,
        |branch| {
            let api = connect().ok()?;
            compare_branches(api.as_ref(), now, repo, &default_branch, &branch.name).ok()
        },
    );
    let info = |branch: github_sync::Branch, counts: Option<(i64, i64)>| BranchInfo {
        repo: repo.to_string(),
        is_default: branch.name == default_branch,
        name: branch.name,
        sha: branch.sha,
        committed_at: branch.committed_at,
        protected: branch.protected,
        ahead: counts.map(|(ahead, _)| ahead),
        behind: counts.map(|(_, behind)| behind),
    };
    let mut counts = compared.into_iter().chain(std::iter::repeat(None));
    Ok(default
        .into_iter()
        .map(|branch| info(branch, None))
        .chain(
            others
                .into_iter()
                .map(|branch| info(branch, counts.next().flatten())),
        )
        .collect())
}

// The runs of `repos`, newest first. A repository GitHub refuses leaves the others showing;
// every one refused is the first one's failure.
pub(crate) fn read_runs(
    connect: &(dyn Fn() -> Result<Box<dyn GitHubApi>, String> + Sync),
    now: i64,
    repos: &[RepoName],
) -> Result<Vec<RunInfo>, LiveFailure> {
    let listed = bounded(repos, WORKERS, |repo| {
        let api = connect().map_err(LiveFailure::Client)?;
        let runs = list_runs(api.as_ref(), now, repo).map_err(|error| LiveFailure::Api {
            error,
            repo: repo.clone(),
        })?;
        Ok(runs
            .into_iter()
            .map(|run| RunInfo {
                repo: repo.to_string(),
                id: i64::try_from(run.id).unwrap_or(i64::MAX),
                workflow: run.name,
                branch: run.branch,
                status: run.status,
                conclusion: run.conclusion,
                created_at: run.created_at,
                duration_secs: run.duration_secs,
                url: run.url,
            })
            .collect::<Vec<_>>())
    });
    let mut runs = Vec::new();
    let mut first_failure = None;
    let mut read_any = false;
    for each in listed {
        match each {
            Ok(found) => {
                read_any = true;
                runs.extend(found);
            }
            Err(failure) => {
                first_failure.get_or_insert(failure);
            }
        }
    }
    match first_failure {
        Some(failure) if !read_any => Err(failure),
        _ => {
            // Written as GitHub writes times, so the text sorts as time does.
            runs.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            Ok(runs)
        }
    }
}

// `work` over every item with at most `workers` running at once, results in item order.
fn bounded<T: Sync, R: Send>(items: &[T], workers: usize, work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers.min(items.len()) {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::SeqCst);
                    let Some(item) = items.get(at) else { break };
                    let result = work(item);
                    lock(&done).push((at, result));
                }
            });
        }
    });
    let mut done = done
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    done.sort_by_key(|(at, _)| *at);
    done.into_iter().map(|(_, result)| result).collect()
}

impl App {
    // The token's reach, or the words for having none.
    fn live(&self) -> CommandResult<Live> {
        let (token, connect) = self
            .github
            .live_access()
            .ok_or_else(|| CommandError::new(ErrorCode::NotFound, NO_TOKEN))?;
        Ok(Live { token, connect })
    }

    // Live; `ServerOffline` when GitHub can't be reached.
    pub async fn github_branches(&self, repo: String) -> CommandResult<Vec<BranchInfo>> {
        let repo = parse_repo(&repo)?;
        let live = self.live()?;
        tokio::task::spawn_blocking(move || read_branches(&|| live.client(), now(), &repo))
            .await
            .map_err(CommandError::internal)?
            .map_err(command_error)
    }

    // Newest first across `repos`; none for no repositories.
    pub async fn github_runs(&self, repos: Vec<String>) -> CommandResult<Vec<RunInfo>> {
        let repos = repos
            .iter()
            .map(|repo| parse_repo(repo))
            .collect::<CommandResult<Vec<_>>>()?;
        if repos.is_empty() {
            return Ok(Vec::new());
        }
        let live = self.live()?;
        tokio::task::spawn_blocking(move || read_runs(&|| live.client(), now(), &repos))
            .await
            .map_err(CommandError::internal)?
            .map_err(command_error)
    }
}

fn command_error(failure: LiveFailure) -> CommandError {
    match failure {
        LiveFailure::Client(why) => CommandError::internal(why),
        LiveFailure::Api { error, repo } => match error {
            ApiError::Network(_) | ApiError::Server { .. } => {
                CommandError::new(ErrorCode::ServerOffline, "GitHub can’t be reached.")
            }
            ApiError::RateLimited { .. } => CommandError::new(
                ErrorCode::Busy,
                "GitHub asked CortexMD to slow down. Try again in a minute.",
            ),
            ApiError::Unauthorized => CommandError::new(
                ErrorCode::PolicyDenied,
                "GitHub refused this token. It may have expired or been revoked. Replace it in Settings → Advanced.",
            ),
            ApiError::Refused { .. } => CommandError::new(
                ErrorCode::PolicyDenied,
                format!(
                    "GitHub refused access to {repo}. Check the name, and that the token has the repo scope."
                ),
            ),
            ApiError::Invalid(_) => CommandError::internal(error),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    use github_sync::{ApiRequest, ApiResponse, Method, NetworkError};
    use serde_json::{Value, json};

    use super::*;

    const NOW: i64 = 1_765_000_000;

    // Answers each request by its path, so calls may come in any order.
    #[derive(Clone, Default)]
    struct ByPath {
        answers: Arc<HashMap<String, Result<Value, String>>>,
        current: Arc<AtomicUsize>,
        most: Arc<AtomicUsize>,
    }

    impl ByPath {
        fn connect(&self) -> impl Fn() -> Result<Box<dyn GitHubApi>, String> + Sync {
            let api = self.clone();
            move || Ok(Box::new(api.clone()) as Box<dyn GitHubApi>)
        }
    }

    impl GitHubApi for ByPath {
        fn send(&self, request: &ApiRequest) -> Result<ApiResponse, NetworkError> {
            let now = self.current.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(15));
            self.current.fetch_sub(1, Ordering::SeqCst);
            let key = match request.method {
                Method::Post => "/graphql".to_owned(),
                _ => request.path.clone(),
            };
            match self.answers.get(&key) {
                Some(Ok(body)) => Ok(ApiResponse {
                    status: 200,
                    body: body.clone(),
                    ..ApiResponse::default()
                }),
                Some(Err(message)) => Err(NetworkError(message.clone())),
                None => Ok(ApiResponse {
                    status: 404,
                    body: json!({ "message": "Not Found" }),
                    ..ApiResponse::default()
                }),
            }
        }
    }

    fn repo(name: &str) -> RepoName {
        RepoName::parse(name).unwrap()
    }

    fn node(name: &str, date: &str) -> Value {
        json!({ "name": name, "target": { "oid": format!("sha-{name}"), "committedDate": date } })
    }

    fn branch_answers(count: usize) -> Vec<(String, Result<Value, String>)> {
        let mut nodes = vec![node("main", "2026-12-14T00:00:00Z")];
        let mut answers = Vec::new();
        for n in 0..count {
            let name = format!("b{n:02}");
            // Later branches have older commits.
            nodes.push(node(&name, &format!("2026-12-13T00:{:02}:00Z", 59 - n)));
            answers.push((
                format!("/repos/o/r/compare/main...{name}?per_page=1"),
                Ok(json!({ "ahead_by": n, "behind_by": 1 })),
            ));
        }
        let graphql = json!({ "data": { "repository": {
            "defaultBranchRef": { "name": "main" },
            "refs": { "nodes": nodes },
        } } });
        answers.push(("/graphql".to_owned(), Ok(graphql)));
        answers.push((
            "/repos/o/r/branches?protected=true&per_page=100".to_owned(),
            Ok(json!([{ "name": "main" }])),
        ));
        answers
    }

    fn by_path(answers: Vec<(String, Result<Value, String>)>) -> ByPath {
        ByPath {
            answers: Arc::new(answers.into_iter().collect()),
            ..ByPath::default()
        }
    }

    #[test]
    fn counts_come_for_the_newest_branches_only_and_never_for_the_default() {
        let api = by_path(branch_answers(COMPARE_CAP + 3));

        let listed = read_branches(&api.connect(), NOW, &repo("o/r")).unwrap();

        assert_eq!(listed.len(), COMPARE_CAP + 4);
        assert_eq!(listed[0].name, "main");
        assert!(listed[0].is_default && listed[0].protected);
        assert_eq!((listed[0].ahead, listed[0].behind), (None, None));
        assert_eq!((listed[1].ahead, listed[1].behind), (Some(0), Some(1)));
        let last_counted = &listed[COMPARE_CAP];
        assert_eq!(last_counted.ahead, Some(COMPARE_CAP as i64 - 1));
        let capped = &listed[COMPARE_CAP + 1];
        assert_eq!(capped.name, format!("b{COMPARE_CAP:02}"));
        assert_eq!((capped.ahead, capped.behind), (None, None));
        assert!(!capped.is_default && !capped.protected);
    }

    #[test]
    fn comparisons_never_run_more_than_the_workers_at_once() {
        let api = by_path(branch_answers(12));

        read_branches(&api.connect(), NOW, &repo("o/r")).unwrap();

        let most = api.most.load(Ordering::SeqCst);
        assert!((2..=WORKERS).contains(&most), "{most} at once");
    }

    #[test]
    fn a_comparison_that_fails_leaves_that_branch_without_counts() {
        let mut answers = branch_answers(2);
        answers.retain(|(path, _)| !path.contains("b00"));
        answers.push((
            "/repos/o/r/compare/main...b00?per_page=1".to_owned(),
            Err("timed out".to_owned()),
        ));
        let api = by_path(answers);

        let listed = read_branches(&api.connect(), NOW, &repo("o/r")).unwrap();

        assert_eq!(listed[1].ahead, None);
        assert_eq!(listed[2].ahead, Some(1));
    }

    #[test]
    fn unreachable_github_is_the_offline_error() {
        let api = by_path(vec![("/graphql".to_owned(), Err("down".to_owned()))]);

        let failure = read_branches(&api.connect(), NOW, &repo("o/r")).unwrap_err();

        let error = command_error(failure);
        assert_eq!(error.code(), ErrorCode::ServerOffline);
        assert_eq!(error.message(), Some("GitHub can’t be reached."));
    }

    fn run(id: u64, created: &str) -> Value {
        json!({
            "id": id, "name": "CI", "head_branch": "main", "event": "push",
            "status": "completed", "conclusion": "success", "created_at": created,
            "html_url": format!("https://github.com/o/r/actions/runs/{id}"),
        })
    }

    fn runs_path(repo: &str) -> String {
        format!("/repos/{repo}/actions/runs?per_page=30&page=1")
    }

    #[test]
    fn runs_of_every_repository_are_listed_newest_first() {
        let api = by_path(vec![
            (
                runs_path("o/a"),
                Ok(json!({ "total_count": 2, "workflow_runs": [
                    run(1, "2026-12-14T08:00:00Z"), run(2, "2026-12-14T06:00:00Z"),
                ] })),
            ),
            (
                runs_path("o/b"),
                Ok(json!({ "total_count": 1, "workflow_runs": [run(3, "2026-12-14T07:00:00Z")] })),
            ),
        ]);

        let listed = read_runs(&api.connect(), NOW, &[repo("o/a"), repo("o/b")]).unwrap();

        let order: Vec<(&str, i64)> = listed
            .iter()
            .map(|run| (run.repo.as_str(), run.id))
            .collect();
        assert_eq!(order, [("o/a", 1), ("o/b", 3), ("o/a", 2)]);
        assert_eq!(listed[0].workflow.as_deref(), Some("CI"));
    }

    #[test]
    fn a_repository_that_fails_leaves_the_others_and_all_failing_is_an_error() {
        let mixed = by_path(vec![(
            runs_path("o/a"),
            Ok(json!({ "total_count": 1, "workflow_runs": [run(1, "2026-12-14T08:00:00Z")] })),
        )]);
        let listed = read_runs(&mixed.connect(), NOW, &[repo("o/a"), repo("o/gone")]).unwrap();
        assert_eq!(listed.len(), 1);

        let none = by_path(Vec::new());
        let failure = read_runs(&none.connect(), NOW, &[repo("o/gone")]).unwrap_err();
        let error = command_error(failure);
        assert_eq!(error.code(), ErrorCode::PolicyDenied);
        assert!(error.message().unwrap().contains("o/gone"));
    }

    #[test]
    fn bounded_keeps_item_order_whatever_order_work_finishes_in() {
        let items: Vec<u64> = (0..9).collect();
        let squares = bounded(&items, 3, |n| {
            std::thread::sleep(Duration::from_millis(9 - n));
            n * n
        });
        assert_eq!(squares, [0, 1, 4, 9, 16, 25, 36, 49, 64]);
        assert!(bounded(&Vec::<u64>::new(), 3, |n| *n).is_empty());
    }
}
