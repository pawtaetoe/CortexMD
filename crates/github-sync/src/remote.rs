// Typed calls to GitHub over a `GitHubApi`, with its answers sorted into `ApiError`s and
// its rate limits honoured (docs/04 §3, Refresh).

use std::cell::{Cell, RefCell};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use vault_core::{IssueNumber, IssueRef, RepoName};

use crate::api::{ApiRequest, ApiResponse, GitHubApi, Method};
use crate::error::ApiError;
use crate::model::{Checks, IssueState, PullState, Review};
use crate::ops::{FieldValue, IssueDraft, IssueField};

// How long to hold off when a rate limit names no time (GitHub asks for at least a minute).
const DEFAULT_RATE_WAIT_SECS: i64 = 60;
// Newest issues searched for a create's marker before sending it again.
const MARKER_SEARCH_COUNT: usize = 50;
// GitHub's largest page.
const COMMENTS_PAGE_SIZE: usize = 100;
// How GraphQL words giving up on its side; it doesn't always give the error a type.
const GAVE_UP: &str = "Something went wrong while executing your query";
const ADD_COMMENT: &str = "mutation AddComment($subject: ID!, $body: String!) {
  addComment(input: {subjectId: $subject, body: $body}) {
    commentEdge { node { id body createdAt author { login } } }
  }
}";

// The project item field values both refresh and replay read.
pub(crate) const FIELD_VALUE_NODES: &str = "fieldValues(first: 50) { nodes {
    ... on ProjectV2ItemFieldSingleSelectValue { name field { ... on ProjectV2FieldCommon { id } } }
    ... on ProjectV2ItemFieldTextValue { text field { ... on ProjectV2FieldCommon { id } } }
    ... on ProjectV2ItemFieldNumberValue { number field { ... on ProjectV2FieldCommon { id } } }
    ... on ProjectV2ItemFieldDateValue { date field { ... on ProjectV2FieldCommon { id } } }
} }";

// An issue as GitHub has it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RemoteIssue {
    pub repo: RepoName,
    pub number: u64,
    pub node_id: String,
    pub title: String,
    pub body: String,
    pub state: IssueState,
    pub author: Option<String>,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    pub milestone: Option<String>,
    pub issue_type: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl RemoteIssue {
    pub fn issue_ref(&self) -> IssueRef {
        IssueRef {
            repo: self.repo.clone(),
            number: IssueNumber::Real(self.number),
        }
    }

    // One field as an edit's JSON holds it.
    pub fn field(&self, field: IssueField) -> Value {
        match field {
            IssueField::Title => json!(self.title),
            IssueField::Body => json!(self.body),
            IssueField::State => json!(self.state.as_str()),
            IssueField::Labels => json!(self.labels),
            IssueField::Assignees => json!(self.assignees),
            IssueField::Milestone => json!(self.milestone),
            IssueField::IssueType => json!(self.issue_type),
        }
    }
}

// A pull request as GitHub has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RemotePull {
    pub repo: RepoName,
    pub number: u64,
    pub node_id: String,
    pub title: String,
    pub body: String,
    pub state: PullState,
    pub draft: bool,
    pub author: Option<String>,
    pub head: String,
    pub base: String,
    pub review: Option<Review>,
    pub checks: Option<Checks>,
    pub created_at: String,
    pub updated_at: String,
}

impl RemotePull {
    pub fn pull_ref(&self) -> IssueRef {
        IssueRef {
            repo: self.repo.clone(),
            number: IssueNumber::Real(self.number),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RemoteComment {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
}

// What is known of the comments already sent to one issue or pull request.
pub(crate) struct EarlierComments {
    // Each sent op's text, and the earliest its comment can have been made.
    pub sent: Vec<(String, String)>,
    pub mirrored: Vec<RemoteComment>,
}

// A comment as GraphQL lists it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommentNode {
    id: String,
    body: String,
    created_at: String,
    author: Option<Login>,
}

impl CommentNode {
    pub fn into_comment(self) -> RemoteComment {
        RemoteComment {
            id: self.id,
            author: self.author.map(|author| author.login),
            body: self.body,
            created_at: self.created_at,
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Login {
    pub login: String,
}

#[derive(Deserialize)]
pub(crate) struct Named {
    pub name: String,
}

#[derive(Deserialize)]
pub(crate) struct Titled {
    pub title: String,
}

#[derive(Deserialize)]
pub(crate) struct Nodes<T> {
    #[serde(default = "Vec::new")]
    pub nodes: Vec<T>,
}

// A project item's field value as GraphQL lists it; other field kinds come back empty.
#[derive(Deserialize)]
pub(crate) struct FieldValueNode {
    name: Option<String>,
    text: Option<String>,
    number: Option<f64>,
    date: Option<String>,
    field: Option<FieldId>,
}

#[derive(Deserialize)]
struct FieldId {
    id: Option<String>,
}

impl FieldValueNode {
    // `(field id, value)`, or `None` for a kind the mirror doesn't keep.
    pub fn into_value(self) -> Option<(String, FieldValue)> {
        let field = self.field?.id?;
        let value = match (self.name, self.text, self.number, self.date) {
            (Some(option), ..) => FieldValue::Option(option),
            (_, Some(text), ..) => FieldValue::Text(text),
            (_, _, Some(number), _) => FieldValue::Number(number),
            (.., Some(date)) => FieldValue::Date(date),
            _ => return None,
        };
        Some((field, value))
    }
}

#[derive(Deserialize)]
struct RestIssue {
    number: u64,
    node_id: String,
    title: String,
    body: Option<String>,
    state: String,
    user: Option<Login>,
    #[serde(default)]
    labels: Vec<Named>,
    #[serde(default)]
    assignees: Vec<Login>,
    milestone: Option<Titled>,
    #[serde(rename = "type")]
    issue_type: Option<Named>,
    created_at: String,
    updated_at: String,
    // Set on pull requests, which the issues list also returns.
    pull_request: Option<Value>,
}

#[derive(Deserialize)]
struct RestComment {
    node_id: String,
    user: Option<Login>,
    body: String,
    created_at: String,
}

impl RestComment {
    fn into_comment(self) -> RemoteComment {
        RemoteComment {
            id: self.node_id,
            author: self.user.map(|user| user.login),
            body: self.body,
            created_at: self.created_at,
        }
    }
}

pub(crate) struct Remote<'a> {
    api: &'a dyn GitHubApi,
    now: i64,
    // Unix seconds until which nothing is sent, from GitHub's rate limits.
    blocked_until: Cell<Option<i64>>,
    // `x-oauth-scopes` as last answered.
    scopes: RefCell<Option<String>>,
    // The last answer sorted as `ApiError::Refused`, for the admin tier's plain errors.
    refusal: RefCell<Option<ApiResponse>>,
}

impl<'a> Remote<'a> {
    pub fn new(api: &'a dyn GitHubApi, now: i64, blocked_until: Option<i64>) -> Self {
        Self {
            api,
            now,
            blocked_until: Cell::new(blocked_until),
            scopes: RefCell::new(None),
            refusal: RefCell::new(None),
        }
    }

    pub fn refusal(&self) -> Option<ApiResponse> {
        self.refusal.borrow().clone()
    }

    pub fn blocked_until(&self) -> Option<i64> {
        self.blocked_until.get()
    }

    pub fn scopes(&self) -> Option<String> {
        self.scopes.borrow().clone()
    }

    // GraphQL `data`; errors in the answer refuse it, unless they are a rate limit or GitHub
    // giving up, which pass.
    pub fn graphql(&self, query: &str, variables: Value) -> Result<Value, ApiError> {
        let body = json!({ "query": query, "variables": variables });
        let answer = self.call(&ApiRequest::with_body(
            Method::Post,
            "/graphql".to_owned(),
            body,
        ))?;
        let errors = answer.get("errors").and_then(Value::as_array);
        if let Some(errors) = errors.filter(|errors| !errors.is_empty()) {
            if errors.iter().any(|error| error["type"] == "RATE_LIMITED") {
                return Err(self.block(self.now + DEFAULT_RATE_WAIT_SECS));
            }
            if errors.iter().all(gave_up) {
                return Err(ApiError::Unfinished);
            }
            let messages: Vec<&str> = errors
                .iter()
                .filter_map(|error| error["message"].as_str())
                .collect();
            return Err(ApiError::Refused {
                status: 200,
                message: messages.join("; "),
            });
        }
        match answer.get("data") {
            Some(data) if !data.is_null() => Ok(data.clone()),
            _ => Err(ApiError::Invalid(
                "a GraphQL answer without data".to_owned(),
            )),
        }
    }

    pub fn issue(&self, repo: &RepoName, number: u64) -> Result<RemoteIssue, ApiError> {
        let body = self.call(&ApiRequest::get(format!("/repos/{repo}/issues/{number}")))?;
        rest_issue(repo, decode(body)?)
    }

    // Opens an issue whose body already carries its op's marker.
    pub fn create_issue(
        &self,
        repo: &RepoName,
        draft: &IssueDraft,
        body: &str,
    ) -> Result<RemoteIssue, ApiError> {
        let mut fields = json!({
            "title": draft.title,
            "body": body,
            "labels": draft.labels,
            "assignees": draft.assignees,
        });
        if let Some(issue_type) = &draft.issue_type {
            fields["type"] = json!(issue_type);
        }
        let path = format!("/repos/{repo}/issues");
        let answer = self.call(&ApiRequest::with_body(Method::Post, path, fields))?;
        rest_issue(repo, decode(answer)?)
    }

    pub fn patch_issue(
        &self,
        repo: &RepoName,
        number: u64,
        fields: Value,
    ) -> Result<RemoteIssue, ApiError> {
        let path = format!("/repos/{repo}/issues/{number}");
        let answer = self.call(&ApiRequest::with_body(Method::Patch, path, fields))?;
        rest_issue(repo, decode(answer)?)
    }

    pub fn comment(
        &self,
        repo: &RepoName,
        number: u64,
        body: &str,
    ) -> Result<RemoteComment, ApiError> {
        let path = format!("/repos/{repo}/issues/{number}/comments");
        let answer = self.call(&ApiRequest::with_body(
            Method::Post,
            path,
            json!({ "body": body }),
        ))?;
        let comment: RestComment = decode(answer)?;
        Ok(comment.into_comment())
    }

    // A comment on any commentable node, such as a pull request, by its GraphQL id.
    pub fn add_comment(&self, subject: &str, body: &str) -> Result<RemoteComment, ApiError> {
        let data = self.graphql(ADD_COMMENT, json!({ "subject": subject, "body": body }))?;
        let node: CommentNode = decode(data["addComment"]["commentEdge"]["node"].clone())?;
        Ok(node.into_comment())
    }

    // The newest issue whose body holds `marker`, among the last few opened.
    pub fn find_marked(
        &self,
        repo: &RepoName,
        marker: &str,
    ) -> Result<Option<RemoteIssue>, ApiError> {
        let path = format!(
            "/repos/{repo}/issues?state=all&sort=created&direction=desc&per_page={MARKER_SEARCH_COUNT}",
        );
        let issues: Vec<RestIssue> = decode(self.call(&ApiRequest::get(path))?)?;
        let marked = issues.into_iter().find(|issue| {
            issue.pull_request.is_none()
                && issue
                    .body
                    .as_deref()
                    .is_some_and(|body| body.contains(marker))
        });
        marked.map(|issue| rest_issue(repo, issue)).transpose()
    }

    // The first comment by the token's user saying `body`, among those on an issue or pull
    // request made at `since` or later. Mirrored ones are passed over, one for each sent op
    // with that text whose comment isn't mirrored from before `since`.
    pub fn find_comment(
        &self,
        repo: &RepoName,
        number: u64,
        body: &str,
        since: &str,
        earlier: &EarlierComments,
    ) -> Result<Option<RemoteComment>, ApiError> {
        let login = self.login()?;
        let text = comparable(body);
        let same = |comment: &RemoteComment| {
            let author = comment.author.as_deref().unwrap_or_default();
            author.eq_ignore_ascii_case(&login) && comparable(&comment.body) == text
        };
        let sent: Vec<&str> = earlier
            .sent
            .iter()
            .filter(|(body, _)| comparable(body) == text)
            .map(|(_, from)| from.as_str())
            .collect();
        let older = sent.iter().min().map_or(0, |from| {
            let before = |comment: &&RemoteComment| {
                let at = comment.created_at.as_str();
                same(comment) && at >= *from && at < since
            };
            earlier.mirrored.iter().filter(before).count()
        });
        let mut skip = sent.len().saturating_sub(older);
        let mut page = 1;
        loop {
            let listed: Vec<RestComment> = self.get(format!(
                "/repos/{repo}/issues/{number}/comments?since={since}&per_page={COMMENTS_PAGE_SIZE}&page={page}",
            ))?;
            let full = listed.len() == COMMENTS_PAGE_SIZE;
            let found = listed
                .into_iter()
                .map(RestComment::into_comment)
                .find(|comment| {
                    // GitHub's `since` also lists older comments edited lately.
                    if !same(comment) || comment.created_at.as_str() < since {
                        return false;
                    }
                    let passed =
                        skip > 0 && earlier.mirrored.iter().any(|known| known.id == comment.id);
                    skip -= usize::from(passed);
                    !passed
                });
            if found.is_some() || !full {
                return Ok(found);
            }
            page += 1;
        }
    }

    // The login of the token's user.
    pub fn login(&self) -> Result<String, ApiError> {
        let user: Login = self.get("/user".to_owned())?;
        Ok(user.login)
    }

    // A REST GET's answer, decoded.
    pub fn get<T: DeserializeOwned>(&self, path: String) -> Result<T, ApiError> {
        decode(self.call(&ApiRequest::get(path))?)
    }

    // Any request; the answer's body as is, `Null` when it had none.
    pub fn call(&self, request: &ApiRequest) -> Result<Value, ApiError> {
        if let Some(until) = self.blocked_until.get().filter(|until| *until > self.now) {
            return Err(ApiError::RateLimited { until });
        }
        let response = self.api.send(request)?;
        if response.oauth_scopes.is_some() {
            self.scopes.replace(response.oauth_scopes.clone());
        }
        let resume = self.resume_at(&response);
        if response.ratelimit_remaining == Some(0) {
            self.block(resume);
        }
        let message = response.body["message"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let limited = response.retry_after.is_some()
            || response.ratelimit_remaining == Some(0)
            || message.to_ascii_lowercase().contains("rate limit");
        match response.status {
            200..=299 => Ok(response.body),
            401 => Err(ApiError::Unauthorized),
            403 | 429 if limited => Err(self.block(resume)),
            500..=599 => Err(ApiError::Server {
                status: response.status,
            }),
            status => {
                self.refusal.replace(Some(response));
                Err(ApiError::Refused { status, message })
            }
        }
    }

    // When a rate-limited request may be sent again: `retry-after`, else the window's reset.
    fn resume_at(&self, response: &ApiResponse) -> i64 {
        let after = response
            .retry_after
            .map(|secs| self.now + i64::try_from(secs).unwrap_or(i64::MAX - self.now));
        after
            .or(response.ratelimit_reset)
            .unwrap_or(self.now + DEFAULT_RATE_WAIT_SECS)
    }

    fn block(&self, until: i64) -> ApiError {
        let until = self
            .blocked_until
            .get()
            .map_or(until, |held| held.max(until));
        self.blocked_until.set(Some(until));
        ApiError::RateLimited { until }
    }
}

pub(crate) fn decode<T: DeserializeOwned>(value: Value) -> Result<T, ApiError> {
    serde_json::from_value(value).map_err(|error| ApiError::Invalid(error.to_string()))
}

// Whether a GraphQL error is GitHub failing, not refusing.
fn gave_up(error: &Value) -> bool {
    let message = error["message"].as_str().unwrap_or_default();
    error["type"] == "INTERNAL" || message.starts_with(GAVE_UP)
}

// A comment's text without what GitHub may store differently: line endings and trailing space.
fn comparable(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end().to_owned()
}

fn rest_issue(repo: &RepoName, issue: RestIssue) -> Result<RemoteIssue, ApiError> {
    let state = IssueState::parse(&issue.state)
        .ok_or_else(|| ApiError::Invalid(format!("issue state {}", issue.state)))?;
    Ok(RemoteIssue {
        repo: repo.clone(),
        number: issue.number,
        node_id: issue.node_id,
        title: issue.title,
        body: issue.body.unwrap_or_default(),
        state,
        author: issue.user.map(|user| user.login),
        labels: issue.labels.into_iter().map(|label| label.name).collect(),
        assignees: issue.assignees.into_iter().map(|user| user.login).collect(),
        milestone: issue.milestone.map(|milestone| milestone.title),
        issue_type: issue.issue_type.map(|issue_type| issue_type.name),
        created_at: issue.created_at,
        updated_at: issue.updated_at,
    })
}
