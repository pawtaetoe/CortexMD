// Reads straight from GitHub with the everyday token, never mirrored: a repository's branches,
// how far one is from another, and its recent Actions runs (docs/04 §3, live reads).

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde_json::json;
use vault_core::RepoName;

use crate::admin::{Run, fetch_runs};
use crate::api::GitHubApi;
use crate::error::ApiError;
use crate::remote::{Named, Remote, decode};

// Most branches read: the newest by last commit.
const BRANCH_LIMIT: usize = 100;
// Branch names keep their slashes, as `feature/x` is one name in a compare path.
pub(crate) const BRANCH_PATH: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

const BRANCHES_QUERY: &str = "query Branches($owner: String!, $name: String!, $first: Int!) {
  repository(owner: $owner, name: $name) {
    defaultBranchRef { name }
    refs(refPrefix: \"refs/heads/\", first: $first, orderBy: {field: TAG_COMMIT_DATE, direction: DESC}) {
      nodes { name target { oid ... on Commit { committedDate } } }
    }
  }
}";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub sha: String,
    pub committed_at: String,
    pub protected: bool,
}

// The default branch's name, and the branches newest commit first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branches {
    pub default_branch: String,
    pub branches: Vec<Branch>,
}

#[derive(Deserialize)]
struct Answer {
    repository: Option<Repository>,
}

#[derive(Deserialize)]
struct Repository {
    #[serde(rename = "defaultBranchRef")]
    default_branch: Option<Named>,
    refs: Refs,
}

#[derive(Deserialize)]
struct Refs {
    nodes: Vec<Ref>,
}

#[derive(Deserialize)]
struct Ref {
    name: String,
    target: Option<Target>,
}

#[derive(Deserialize)]
struct Target {
    oid: String,
    #[serde(rename = "committedDate")]
    committed_date: Option<String>,
}

#[derive(Deserialize)]
struct Compared {
    ahead_by: i64,
    behind_by: i64,
}

// `repo`'s branches with their last commits and which are protected.
pub fn list_branches(api: &dyn GitHubApi, now: i64, repo: &RepoName) -> Result<Branches, ApiError> {
    let remote = Remote::new(api, now, None);
    let variables = json!({ "owner": repo.owner(), "name": repo.name(), "first": BRANCH_LIMIT });
    let data = remote.graphql(BRANCHES_QUERY, variables)?;
    let answer: Answer = decode(data)?;
    let found = answer.repository.ok_or_else(|| ApiError::Refused {
        status: 404,
        message: "Not Found".to_owned(),
    })?;
    let protected: Vec<Named> = remote.get(format!(
        "/repos/{repo}/branches?protected=true&per_page={BRANCH_LIMIT}"
    ))?;
    let mut branches: Vec<Branch> = found
        .refs
        .nodes
        .into_iter()
        .filter_map(|node| {
            let target = node.target?;
            Some(Branch {
                protected: protected.iter().any(|each| each.name == node.name),
                name: node.name,
                sha: target.oid,
                committed_at: target.committed_date.unwrap_or_default(),
            })
        })
        .collect();
    branches.sort_by(|a, b| b.committed_at.cmp(&a.committed_at));
    let default_branch = found
        .default_branch
        .map(|branch| branch.name)
        .unwrap_or_default();
    Ok(Branches {
        default_branch,
        branches,
    })
}

// `(ahead, behind)`: how many commits `head` has that `base` lacks, and the other way.
pub fn compare_branches(
    api: &dyn GitHubApi,
    now: i64,
    repo: &RepoName,
    base: &str,
    head: &str,
) -> Result<(i64, i64), ApiError> {
    let encode = |name: &str| utf8_percent_encode(name, BRANCH_PATH).to_string();
    let path = format!(
        "/repos/{repo}/compare/{}...{}?per_page=1",
        encode(base),
        encode(head),
    );
    let compared: Compared = Remote::new(api, now, None).get(path)?;
    Ok((compared.ahead_by, compared.behind_by))
}

// `repo`'s latest page of Actions runs, newest first.
pub fn list_runs(api: &dyn GitHubApi, now: i64, repo: &RepoName) -> Result<Vec<Run>, ApiError> {
    Ok(fetch_runs(&Remote::new(api, now, None), repo, None, 1)?.runs)
}
