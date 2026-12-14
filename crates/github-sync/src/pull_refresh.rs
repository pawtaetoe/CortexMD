// Brings a repository's pull requests into the mirror (space-repos plan, Phase C). GitHub
// can't filter them by `updatedAt`, so they are read newest first until one is older than
// the repository's pull request cursor.

use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};
use vault_core::RepoName;

use crate::clock::now_secs;
use crate::error::{ApiError, Error, Result};
use crate::mirror::{Mirror, keep, remote};
use crate::model::{Checks, PullState, RefreshReport, Review};
use crate::refresh::{Page, cursor, set_cursor};
use crate::remote::{CommentNode, Login, Nodes, Remote, RemoteComment, RemotePull, decode};
use crate::tables;

// A pull request's fields as both queries read them.
macro_rules! pull_fields {
    () => {
        "id number title body state isDraft merged createdAt updatedAt
        author { login }
        headRefName baseRefName reviewDecision
        commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }
        comments(last: 10) { nodes { id body createdAt author { login } } }"
    };
}

const REPO_PULLS: &str = concat!(
    "query RepoPulls($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) {
    nameWithOwner
    pullRequests(first: 50, after: $after, orderBy: {field: UPDATED_AT, direction: DESC}) {
      pageInfo { hasNextPage endCursor }
      nodes { ",
    pull_fields!(),
    " }
    }
  }
}"
);

const ONE_PULL: &str = concat!(
    "query OnePull($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    nameWithOwner
    pullRequest(number: $number) { ",
    pull_fields!(),
    " }
  }
}"
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullNode {
    id: String,
    number: u64,
    title: String,
    body: String,
    state: String,
    is_draft: bool,
    merged: bool,
    created_at: String,
    updated_at: String,
    author: Option<Login>,
    head_ref_name: String,
    base_ref_name: String,
    review_decision: Option<String>,
    commits: Option<Nodes<CommitNode>>,
    comments: Option<Nodes<CommentNode>>,
}

#[derive(Deserialize)]
struct CommitNode {
    commit: Option<Commit>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Commit {
    status_check_rollup: Option<Rollup>,
}

#[derive(Deserialize)]
struct Rollup {
    state: String,
}

impl Mirror {
    // Refreshes each repository's pull requests in turn, as `refresh` does its issues.
    pub fn refresh_pulls(&mut self, repos: &[RepoName]) -> Result<RefreshReport> {
        self.each_repo(repos, refresh_repo_pulls)
    }

    // Brings one pull request and its last comments up to date, after a live write to it;
    // the repository's cursor stays where it is.
    pub fn refresh_one_pull(&mut self, repo: &RepoName, number: u64) -> Result<()> {
        let remote = remote(&self.conn, self.api.as_deref(), now_secs())?;
        let result = refresh_pull(&mut self.conn, &remote, repo, number);
        keep(&self.conn, &remote)?;
        result
    }
}

fn refresh_pull(
    conn: &mut Connection,
    remote: &Remote,
    repo: &RepoName,
    number: u64,
) -> Result<()> {
    let variables = json!({ "owner": repo.owner(), "name": repo.name(), "number": number });
    let data = remote.graphql(ONE_PULL, variables)?;
    let canonical = canonical_repo(&data)?;
    let node = &data["repository"]["pullRequest"];
    if node.is_null() {
        return Err(Error::NotFound(format!("{repo}#{number}")));
    }
    let tx = conn.transaction()?;
    store_pull(&tx, &canonical, decode(node.clone())?)?;
    tx.commit()?;
    Ok(())
}

// The repository's name as GitHub writes it, which the mirror keys rows by.
fn canonical_repo(data: &Value) -> Result<RepoName> {
    let named = data["repository"]["nameWithOwner"]
        .as_str()
        .unwrap_or_default();
    Ok(RepoName::parse(named).ok_or_else(|| ApiError::Invalid(format!("repository {named}")))?)
}

// Pages are written as they come; the cursor moves only once the run reaches it, so a run cut
// short reads the same pull requests again next time.
fn refresh_repo_pulls(
    conn: &mut Connection,
    remote: &Remote,
    repo: &RepoName,
    report: &mut RefreshReport,
) -> Result<()> {
    let scope = format!("pulls:{}", repo.as_str().to_ascii_lowercase());
    let since = cursor(conn, &scope)?;
    let mut newest: Option<String> = None;
    let mut after: Option<String> = None;
    loop {
        let variables = json!({ "owner": repo.owner(), "name": repo.name(), "after": after });
        let data = remote.graphql(REPO_PULLS, variables)?;
        let canonical = canonical_repo(&data)?;
        let page: Page<PullNode> = decode(data["repository"]["pullRequests"].clone())?;
        let tx = conn.transaction()?;
        let mut reached = false;
        for node in page.nodes {
            // Older than the cursor: written last time. One updated at it is written again.
            if since
                .as_deref()
                .is_some_and(|since| node.updated_at.as_str() < since)
            {
                reached = true;
                break;
            }
            newest.get_or_insert_with(|| node.updated_at.clone());
            store_pull(&tx, &canonical, node)?;
            report.pulls += 1;
        }
        after = page.page_info.next();
        if reached || after.is_none() {
            if let Some(newest) = &newest {
                set_cursor(&tx, &scope, newest)?;
            }
            tx.commit()?;
            return Ok(());
        }
        tx.commit()?;
    }
}

fn store_pull(conn: &Connection, repo: &RepoName, node: PullNode) -> Result<()> {
    let state = match node.merged {
        true => PullState::Merged,
        false => PullState::parse(&node.state)
            .ok_or_else(|| ApiError::Invalid(format!("pull request state {}", node.state)))?,
    };
    let checks = node
        .commits
        .and_then(|commits| commits.nodes.into_iter().next())
        .and_then(|head| head.commit?.status_check_rollup)
        .and_then(|rollup| Checks::parse(&rollup.state));
    let pull = RemotePull {
        repo: repo.clone(),
        number: node.number,
        node_id: node.id,
        title: node.title,
        body: node.body,
        state,
        draft: node.is_draft,
        author: node.author.map(|author| author.login),
        head: node.head_ref_name,
        base: node.base_ref_name,
        review: node.review_decision.as_deref().and_then(Review::parse),
        checks,
        created_at: node.created_at,
        updated_at: node.updated_at,
    };
    tables::upsert_pull(conn, &pull)?;
    let comments: Vec<RemoteComment> = node
        .comments
        .map(|comments| comments.nodes)
        .unwrap_or_default()
        .into_iter()
        .map(CommentNode::into_comment)
        .collect();
    tables::replace_pr_comments(conn, &pull.pull_ref(), &comments)
}
