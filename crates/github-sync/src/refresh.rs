// Brings the mirror up to date from GitHub's GraphQL API (docs/04 §3, Refresh): issues
// incrementally by `updatedAt` from each repository's cursor, then the items of its projects.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use vault_core::{IssueNumber, IssueRef, RepoName};

use crate::clock::{iso, now_secs};
use crate::error::{ApiError, Error, Result};
use crate::mirror::{Mirror, keep, remote};
use crate::model::{IssueState, RefreshReport};
use crate::reads::FieldOption;
use crate::remote::{
    CommentNode, FIELD_VALUE_NODES, FieldValueNode, Login, Named, Nodes, Remote, RemoteComment,
    RemoteIssue, Titled, decode,
};
use crate::tables;

// Repository metadata and the first page of each list; `rest_of` fetches the remaining pages.
const REPO_META: &str = "query RepoMeta($owner: String!, $name: String!) {
  repository(owner: $owner, name: $name) {
    id nameWithOwner
    labels(first: 100) { pageInfo { hasNextPage endCursor } nodes { name color } }
    milestones(first: 100) { pageInfo { hasNextPage endCursor } nodes { number title state } }
    issueTypes(first: 50) { nodes { name } }
    projectsV2(first: 20) { pageInfo { hasNextPage endCursor } nodes {
      id number title closed viewerCanUpdate
      owner { ... on User { login } ... on Organization { login } }
      fields(first: 50) { nodes {
        ... on ProjectV2FieldCommon { id name dataType }
        ... on ProjectV2SingleSelectField { options { id name } }
      } }
    } }
  }
}";

// Later pages of one list in REPO_META.
const REPO_LABELS: &str = "query RepoLabels($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) {
    labels(first: 100, after: $after) { pageInfo { hasNextPage endCursor } nodes { name color } }
  }
}";

const REPO_MILESTONES: &str =
    "query RepoMilestones($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) {
    milestones(first: 100, after: $after) {
      pageInfo { hasNextPage endCursor } nodes { number title state }
    }
  }
}";

const REPO_PROJECTS: &str = "query RepoProjects($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) {
    projectsV2(first: 20, after: $after) { pageInfo { hasNextPage endCursor } nodes {
      id number title closed viewerCanUpdate
      owner { ... on User { login } ... on Organization { login } }
      fields(first: 50) { nodes {
        ... on ProjectV2FieldCommon { id name dataType }
        ... on ProjectV2SingleSelectField { options { id name } }
      } }
    } }
  }
}";

const REPO_ISSUES: &str = "query RepoIssues($owner: String!, $name: String!, $since: DateTime, $after: String) {
  repository(owner: $owner, name: $name) {
    issues(first: 50, after: $after, orderBy: {field: UPDATED_AT, direction: ASC}, filterBy: {since: $since}) {
      pageInfo { hasNextPage endCursor }
      nodes {
        id number title body state createdAt updatedAt
        author { login }
        labels(first: 100) { pageInfo { hasNextPage endCursor } nodes { name } }
        # GitHub allows at most 10 assignees per issue.
        assignees(first: 20) { nodes { login } }
        milestone { title }
        issueType { name }
        subIssues(first: 100) {
          pageInfo { hasNextPage endCursor } nodes { number repository { nameWithOwner } }
        }
        comments(last: 10) { nodes { id body createdAt author { login } } }
      }
    }
  }
}";

// Every issue's number, open or closed, for the sweep.
const REPO_ISSUE_NUMBERS: &str =
    "query RepoIssueNumbers($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) {
    issues(first: 100, after: $after, states: [OPEN, CLOSED]) {
      pageInfo { hasNextPage endCursor } nodes { number }
    }
  }
}";

// How often a repository's issues are listed in full to find those gone from GitHub.
const SWEEP_EVERY_SECS: i64 = 24 * 60 * 60;

// Later pages of one issue's lists in REPO_ISSUES.
const ISSUE_LABELS: &str = "query IssueLabels($id: ID!, $after: String) {
  node(id: $id) { ... on Issue {
    labels(first: 100, after: $after) { pageInfo { hasNextPage endCursor } nodes { name } }
  } }
}";

const ISSUE_SUB_ISSUES: &str = "query IssueSubIssues($id: ID!, $after: String) {
  node(id: $id) { ... on Issue {
    subIssues(first: 100, after: $after) {
      pageInfo { hasNextPage endCursor } nodes { number repository { nameWithOwner } }
    }
  } }
}";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepoMeta {
    id: String,
    name_with_owner: String,
    labels: Page<Label>,
    milestones: Page<Milestone>,
    issue_types: Option<Nodes<Named>>,
    projects_v2: Page<ProjectNode>,
}

// A repository's metadata with every page of each list fetched.
struct Meta {
    id: String,
    labels: Vec<Label>,
    milestones: Vec<Milestone>,
    issue_types: Vec<Named>,
    projects: Vec<ProjectNode>,
}

#[derive(Deserialize)]
struct Label {
    name: String,
    color: String,
}

#[derive(Deserialize)]
struct Milestone {
    number: u64,
    title: String,
    state: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectNode {
    id: String,
    number: u64,
    title: String,
    closed: bool,
    viewer_can_update: bool,
    owner: Option<OwnerNode>,
    fields: Nodes<FieldNode>,
}

#[derive(Deserialize)]
struct OwnerNode {
    login: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FieldNode {
    id: Option<String>,
    name: Option<String>,
    data_type: Option<String>,
    #[serde(default)]
    options: Vec<FieldOption>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page<T> {
    pub page_info: PageInfo,
    #[serde(default = "Vec::new")]
    pub nodes: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

impl PageInfo {
    // The cursor to ask for the next page from, if there is one.
    pub fn next(self) -> Option<String> {
        match self {
            PageInfo {
                has_next_page: true,
                end_cursor: Some(end),
            } => Some(end),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IssueNode {
    id: String,
    number: u64,
    title: String,
    body: String,
    state: String,
    created_at: String,
    updated_at: String,
    author: Option<Login>,
    labels: Option<Page<Named>>,
    assignees: Option<Nodes<Login>>,
    milestone: Option<Titled>,
    issue_type: Option<Named>,
    sub_issues: Option<Page<IssueLink>>,
    comments: Option<Nodes<CommentNode>>,
}

// An issue with every page of its labels and sub-issues fetched.
struct FullIssue {
    node: IssueNode,
    labels: Vec<Named>,
    sub_issues: Vec<IssueLink>,
}

#[derive(Deserialize)]
struct NumberNode {
    number: u64,
}

#[derive(Deserialize)]
struct IssueLink {
    number: Option<u64>,
    repository: Option<RepoLink>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepoLink {
    name_with_owner: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemNode {
    id: String,
    updated_at: String,
    content: Option<IssueLink>,
    field_values: Nodes<FieldValueNode>,
}

impl Mirror {
    // Refreshes each repository in turn; one GitHub refuses or can't reach is reported and
    // the rest still run, but a rate limit holds every request after it.
    pub fn refresh(&mut self, repos: &[RepoName]) -> Result<RefreshReport> {
        self.each_repo(repos, refresh_repo)
    }

    // Runs `step` on each repository in turn, as `refresh` does.
    pub(crate) fn each_repo(
        &mut self,
        repos: &[RepoName],
        step: impl Fn(&mut Connection, &Remote, &RepoName, &mut RefreshReport) -> Result<()>,
    ) -> Result<RefreshReport> {
        let remote = remote(&self.conn, self.api.as_deref(), now_secs())?;
        let mut report = RefreshReport::default();
        let mut result = Ok(());
        for repo in repos {
            match step(&mut self.conn, &remote, repo, &mut report) {
                Ok(()) => {}
                Err(Error::Api(error)) => report.failed.push((repo.clone(), error.to_string())),
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
        }
        keep(&self.conn, &remote)?;
        result.map(|()| report)
    }
}

fn refresh_repo(
    conn: &mut Connection,
    remote: &Remote,
    repo: &RepoName,
    report: &mut RefreshReport,
) -> Result<()> {
    let names = json!({ "owner": repo.owner(), "name": repo.name() });
    let data = remote.graphql(REPO_META, names.clone())?;
    let first: RepoMeta = decode(data["repository"].clone())?;
    let canonical = RepoName::parse(&first.name_with_owner)
        .ok_or_else(|| ApiError::Invalid(format!("repository {}", first.name_with_owner)))?;
    // Every page is fetched before the stored lists are replaced, so a failed page keeps them.
    let meta = Meta {
        id: first.id,
        labels: rest_of(
            remote,
            &names,
            REPO_LABELS,
            ("repository", "labels"),
            first.labels,
        )?,
        milestones: rest_of(
            remote,
            &names,
            REPO_MILESTONES,
            ("repository", "milestones"),
            first.milestones,
        )?,
        issue_types: first
            .issue_types
            .map(|types| types.nodes)
            .unwrap_or_default(),
        projects: rest_of(
            remote,
            &names,
            REPO_PROJECTS,
            ("repository", "projectsV2"),
            first.projects_v2,
        )?,
    };
    let projects: Vec<String> = meta
        .projects
        .iter()
        .filter(|project| !project.closed)
        .map(|project| project.id.clone())
        .collect();
    let tx = conn.transaction()?;
    store_meta(&tx, &canonical, meta)?;
    tx.commit()?;

    let scope = format!("repo:{}", repo.as_str().to_ascii_lowercase());
    let since = cursor(conn, &scope)?;
    let mut after: Option<String> = None;
    loop {
        let mut variables = names.clone();
        variables["since"] = json!(since);
        variables["after"] = json!(after);
        let data = remote.graphql(REPO_ISSUES, variables)?;
        let page: Page<IssueNode> = decode(data["repository"]["issues"].clone())?;
        // Fetched before the transaction, so no write waits on GitHub.
        let issues = page
            .nodes
            .into_iter()
            .map(|node| full_issue(remote, node))
            .collect::<Result<Vec<_>>>()?;
        let tx = conn.transaction()?;
        let mut newest = None;
        for issue in issues {
            newest = Some(issue.node.updated_at.clone());
            store_issue(&tx, &canonical, issue)?;
            report.issues += 1;
        }
        // Ordered by `updatedAt`, so a page's last issue is the newest yet.
        if let Some(newest) = newest {
            set_cursor(&tx, &scope, &newest)?;
        }
        tx.commit()?;
        after = page.page_info.next();
        if after.is_none() {
            break;
        }
    }
    // After the issue pass, so an issue it just wrote is in the sweep's listing too.
    sweep(conn, remote, &canonical, &names, &scope, since.is_none())?;
    for project in projects {
        refresh_project(conn, remote, &project, report)?;
    }
    Ok(())
}

// At most once a day, drops the issues GitHub no longer lists: deleted, or moved to another
// repository. A refresh from no cursor lists every issue, so it counts as that day's sweep.
fn sweep(
    conn: &mut Connection,
    remote: &Remote,
    repo: &RepoName,
    names: &Value,
    issue_scope: &str,
    listed_every_issue: bool,
) -> Result<()> {
    let scope = format!("sweep:{}", repo.as_str().to_ascii_lowercase());
    let now = now_secs();
    if listed_every_issue {
        return set_cursor(conn, &scope, &iso(now));
    }
    if cursor(conn, &scope)?.is_some_and(|last| last > iso(now - SWEEP_EVERY_SECS)) {
        return Ok(());
    }
    let data = remote.graphql(REPO_ISSUE_NUMBERS, names.clone())?;
    let first: Page<NumberNode> = decode(data["repository"]["issues"].clone())?;
    let listed = rest_of(
        remote,
        names,
        REPO_ISSUE_NUMBERS,
        ("repository", "issues"),
        first,
    )?;
    let numbers: Vec<u64> = listed.into_iter().map(|node| node.number).collect();
    let tx = conn.transaction()?;
    // Issues newer than the cursor came after the issue pass, perhaps after the listing too.
    let through = cursor(&tx, issue_scope)?;
    tables::prune_issues(&tx, repo, &numbers, through.as_deref())?;
    set_cursor(&tx, &scope, &iso(now))?;
    tx.commit()?;
    Ok(())
}

// `first`'s nodes followed by those of every later page `query` lists under
// `root`.`connection`.
fn rest_of<T: DeserializeOwned>(
    remote: &Remote,
    names: &Value,
    query: &str,
    (root, connection): (&str, &str),
    first: Page<T>,
) -> Result<Vec<T>> {
    let mut nodes = first.nodes;
    let mut after = first.page_info.next();
    while let Some(cursor) = after {
        let mut variables = names.clone();
        variables["after"] = json!(cursor);
        let data = remote.graphql(query, variables)?;
        let page: Page<T> = decode(data[root][connection].clone())?;
        nodes.extend(page.nodes);
        after = page.page_info.next();
    }
    Ok(nodes)
}

// `node` with the later pages of its labels and sub-issues, if it has any.
fn full_issue(remote: &Remote, mut node: IssueNode) -> Result<FullIssue> {
    let id = json!({ "id": node.id });
    let labels = match node.labels.take() {
        Some(first) => rest_of(remote, &id, ISSUE_LABELS, ("node", "labels"), first)?,
        None => Vec::new(),
    };
    let sub_issues = match node.sub_issues.take() {
        Some(first) => rest_of(remote, &id, ISSUE_SUB_ISSUES, ("node", "subIssues"), first)?,
        None => Vec::new(),
    };
    Ok(FullIssue {
        node,
        labels,
        sub_issues,
    })
}

fn store_meta(conn: &Connection, repo: &RepoName, meta: Meta) -> Result<()> {
    let name = repo.as_str();
    conn.execute(
        "INSERT INTO repos (name, node_id) VALUES (?1, ?2)
         ON CONFLICT (name) DO UPDATE SET name = excluded.name, node_id = excluded.node_id",
        params![name, meta.id],
    )?;
    for table in ["labels", "milestones", "issue_types", "project_repos"] {
        conn.execute(&format!("DELETE FROM {table} WHERE repo = ?1"), [name])?;
    }
    for label in meta.labels {
        conn.execute(
            "INSERT OR REPLACE INTO labels (repo, name, color) VALUES (?1, ?2, ?3)",
            params![name, label.name, label.color],
        )?;
    }
    for milestone in meta.milestones {
        conn.execute(
            "INSERT OR REPLACE INTO milestones (repo, number, title, state) VALUES (?1, ?2, ?3, ?4)",
            params![name, milestone.number as i64, milestone.title, milestone.state],
        )?;
    }
    for issue_type in meta.issue_types {
        conn.execute(
            "INSERT OR REPLACE INTO issue_types (repo, name) VALUES (?1, ?2)",
            params![name, issue_type.name],
        )?;
    }
    for project in meta.projects.into_iter().filter(|project| !project.closed) {
        let owner = project
            .owner
            .and_then(|owner| owner.login)
            .unwrap_or_default();
        conn.execute(
            "INSERT INTO projects (id, owner, number, title, can_update) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET owner = excluded.owner, number = excluded.number,
                 title = excluded.title, can_update = excluded.can_update",
            params![
                project.id,
                owner,
                project.number as i64,
                project.title,
                project.viewer_can_update,
            ],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO project_repos (project_id, repo) VALUES (?1, ?2)",
            params![project.id, name],
        )?;
        store_fields(conn, &project.id, project.fields.nodes)?;
    }
    Ok(())
}

// The project's fields in place of those mirrored; values of a dropped field go with it.
fn store_fields(conn: &Connection, project: &str, fields: Vec<FieldNode>) -> Result<()> {
    let mut kept = Vec::new();
    for field in fields {
        let (Some(id), Some(name), Some(data_type)) = (field.id, field.name, field.data_type)
        else {
            continue;
        };
        conn.execute(
            "INSERT INTO project_fields (id, project_id, name, data_type, options)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, data_type = excluded.data_type,
                 options = excluded.options",
            params![
                id,
                project,
                name,
                data_type,
                serde_json::to_string(&field.options)?
            ],
        )?;
        kept.push(id);
    }
    conn.execute(
        "DELETE FROM project_fields WHERE project_id = ?1
         AND id NOT IN (SELECT value FROM json_each(?2))",
        params![project, serde_json::to_string(&kept)?],
    )?;
    Ok(())
}

fn store_issue(conn: &Connection, repo: &RepoName, issue: FullIssue) -> Result<()> {
    let FullIssue {
        node,
        labels,
        sub_issues,
    } = issue;
    let state = IssueState::parse(&node.state)
        .ok_or_else(|| ApiError::Invalid(format!("issue state {}", node.state)))?;
    let issue = RemoteIssue {
        repo: repo.clone(),
        number: node.number,
        node_id: node.id,
        title: node.title,
        body: node.body,
        state,
        author: node.author.map(|author| author.login),
        labels: labels.into_iter().map(|label| label.name).collect(),
        assignees: node
            .assignees
            .map(|users| users.nodes.into_iter().map(|user| user.login).collect())
            .unwrap_or_default(),
        milestone: node.milestone.map(|milestone| milestone.title),
        issue_type: node.issue_type.map(|issue_type| issue_type.name),
        created_at: node.created_at,
        updated_at: node.updated_at,
    };
    let target = issue.issue_ref();
    tables::upsert_issue(conn, &issue)?;
    let comments: Vec<RemoteComment> = node
        .comments
        .map(|comments| comments.nodes)
        .unwrap_or_default()
        .into_iter()
        .map(CommentNode::into_comment)
        .collect();
    tables::replace_comments(conn, &target, &comments)?;
    let children: Vec<IssueRef> = sub_issues.into_iter().filter_map(linked_issue).collect();
    tables::replace_sub_issues(conn, &target, &children)?;
    tables::reapply_pending(conn, Some(&target))
}

// Items of one project: all are listed, as GitHub can't filter them by `updatedAt`, but only
// those changed at or after its cursor are written; items gone from it are dropped.
fn refresh_project(
    conn: &mut Connection,
    remote: &Remote,
    project: &str,
    report: &mut RefreshReport,
) -> Result<()> {
    let query = format!(
        "query ProjectItems($id: ID!, $after: String) {{
  node(id: $id) {{ ... on ProjectV2 {{
    items(first: 50, after: $after) {{
      pageInfo {{ hasNextPage endCursor }}
      nodes {{ id updatedAt content {{ ... on Issue {{ number repository {{ nameWithOwner }} }} }}
        {FIELD_VALUE_NODES} }}
    }}
  }} }}
}}"
    );
    let scope = format!("project:{project}");
    let since = cursor(conn, &scope)?;
    let mut newest = since.clone();
    let mut seen: Vec<String> = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let data = remote.graphql(&query, json!({ "id": project, "after": after }))?;
        let page: Page<ItemNode> = decode(data["node"]["items"].clone())?;
        let tx = conn.transaction()?;
        for item in page.nodes {
            seen.push(item.id.clone());
            // Timestamps are to the second, so items at the cursor are written again: one
            // changed later in that second would otherwise stay stale.
            if since
                .as_deref()
                .is_some_and(|since| item.updated_at.as_str() < since)
            {
                continue;
            }
            if newest
                .as_deref()
                .is_none_or(|newest| item.updated_at.as_str() > newest)
            {
                newest = Some(item.updated_at.clone());
            }
            store_item(&tx, project, item)?;
            report.items += 1;
        }
        tx.commit()?;
        after = page.page_info.next();
        if after.is_none() {
            break;
        }
    }
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM project_items WHERE project_id = ?1
         AND id NOT IN (SELECT value FROM json_each(?2))",
        params![project, serde_json::to_string(&seen)?],
    )?;
    if let Some(newest) = newest {
        set_cursor(&tx, &scope, &newest)?;
    }
    tables::reapply_pending(&tx, None)?;
    tx.commit()?;
    Ok(())
}

fn store_item(conn: &Connection, project: &str, item: ItemNode) -> Result<()> {
    // Draft issues and pull requests are items too; they hold no issue.
    let issue = item.content.and_then(linked_issue);
    let (repo, number) = match &issue {
        Some(issue) => (Some(issue.repo.as_str()), Some(issue.number.to_string())),
        None => (None, None),
    };
    conn.execute(
        "INSERT INTO project_items (id, project_id, repo, number, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (id) DO UPDATE SET repo = excluded.repo, number = excluded.number,
             updated_at = excluded.updated_at",
        params![item.id, project, repo, number, item.updated_at],
    )?;
    conn.execute(
        "DELETE FROM project_field_values WHERE item_id = ?1",
        [&item.id],
    )?;
    for node in item.field_values.nodes {
        if let Some((field, value)) = node.into_value() {
            tables::set_field_value(conn, &item.id, &field, &value)?;
        }
    }
    Ok(())
}

pub(crate) fn cursor(conn: &Connection, scope: &str) -> Result<Option<String>> {
    let at = conn
        .query_row(
            "SELECT updated_at FROM sync_cursors WHERE scope = ?1",
            [scope],
            |row| row.get(0),
        )
        .optional()?;
    Ok(at)
}

pub(crate) fn set_cursor(conn: &Connection, scope: &str, updated_at: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO sync_cursors (scope, updated_at) VALUES (?1, ?2)
         ON CONFLICT (scope) DO UPDATE SET updated_at = excluded.updated_at",
        [scope, updated_at],
    )?;
    Ok(())
}

fn linked_issue(link: IssueLink) -> Option<IssueRef> {
    Some(IssueRef {
        repo: RepoName::parse(&link.repository?.name_with_owner)?,
        number: IssueNumber::Real(link.number?),
    })
}
