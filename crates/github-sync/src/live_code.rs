// A repository's code read live (github-web plan, Code): commits, the file tree, one file,
// releases and tags. Read-only, never mirrored.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vault_core::RepoName;

use crate::api::ApiRequest;
use crate::diff::{DiffFile, RestFile, diff_file};
use crate::error::ApiError;
use crate::live_pulls::RestCommit;
use crate::live_writes::{GitHubLive, branch_path};
use crate::remote::decode;

pub const COMMITS_PAGE: usize = 30;
const RELEASES_PAGE: usize = 30;
const TAG_LIMIT: usize = 50;
// Files past this are linked out rather than shown: 1 MB, GitHub's own inline limit.
pub const FILE_LIMIT: i64 = 1024 * 1024;
// A git mode: symbolic link.
const SYMLINK_MODE: i64 = 0o120_000;
const MARKDOWN: &[&str] = &["md", "markdown", "mdown", "mkd"];
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"];
// A query value encoded whole; slashes too.
const QUERY_VALUE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

const FOLDER: &str = "query Folder($owner: String!, $name: String!, $expression: String!) {
  repository(owner: $owner, name: $name) {
    object(expression: $expression) {
      ... on Tree { oid entries { name type mode object { ... on Blob { byteSize } } } }
    }
  }
}";

const TAGS: &str = "query Tags($owner: String!, $name: String!, $first: Int!) {
  repository(owner: $owner, name: $name) {
    refs(refPrefix: \"refs/tags/\", first: $first, orderBy: {field: TAG_COMMIT_DATE, direction: DESC}) {
      nodes { name target {
        oid
        ... on Commit { committedDate }
        ... on Tag { target { oid ... on Commit { committedDate } } }
      } }
    }
  }
}";

// `title`: the message's first line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CommitInfo {
    pub sha: String,
    pub title: String,
    pub message: String,
    pub author: Option<String>,
    pub authored_at: String,
    pub url: String,
}

// `more`: a later page may hold more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CommitPage {
    pub commits: Vec<CommitInfo>,
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CommitDetail {
    pub info: CommitInfo,
    pub parents: Vec<String>,
    pub additions: i64,
    pub deletions: i64,
    pub files: Vec<DiffFile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
    Submodule,
}

// `path` from the repository root; `size` for files only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TreeEntry {
    pub path: String,
    pub kind: EntryKind,
    pub size: Option<i64>,
}

// The whole tree, or when `truncated` or asked for one folder, only that folder's children.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CodeTree {
    pub sha: String,
    pub truncated: bool,
    pub entries: Vec<TreeEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Text,
    Markdown,
    Image,
    Binary,
    TooLarge,
}

// `text` for text and markdown, `bytes` for an image; `url` the file on github.com.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileContent {
    pub path: String,
    pub size: i64,
    pub kind: FileKind,
    pub text: Option<String>,
    pub bytes: Option<Vec<u8>>,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub size: i64,
    #[serde(rename(deserialize = "browser_download_url"))]
    pub url: String,
}

// `name` the tag when it has none; `published_at` None for a draft; `notes` markdown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReleaseInfo {
    pub name: String,
    pub tag: String,
    pub published_at: Option<String>,
    pub draft: bool,
    pub prerelease: bool,
    pub notes: String,
    pub url: String,
    pub assets: Vec<ReleaseAsset>,
}

// `sha` and `date`: the commit the tag points at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TagInfo {
    pub name: String,
    pub sha: String,
    pub date: Option<String>,
}

#[derive(Deserialize)]
struct RestCommitDetail {
    #[serde(flatten)]
    commit: RestCommit,
    #[serde(default)]
    parents: Vec<Sha>,
    stats: Option<Stats>,
    #[serde(default)]
    files: Vec<RestFile>,
}

#[derive(Deserialize)]
struct Sha {
    sha: String,
}

#[derive(Deserialize)]
struct Stats {
    additions: i64,
    deletions: i64,
}

#[derive(Deserialize)]
struct RestTree {
    sha: String,
    truncated: bool,
    tree: Vec<RestTreeEntry>,
}

#[derive(Deserialize)]
struct RestTreeEntry {
    path: String,
    mode: String,
    #[serde(rename = "type")]
    kind: String,
    size: Option<i64>,
}

#[derive(Deserialize)]
struct FolderTree {
    oid: String,
    entries: Vec<FolderEntry>,
}

#[derive(Deserialize)]
struct FolderEntry {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    mode: i64,
    object: Option<FolderObject>,
}

#[derive(Deserialize)]
struct FolderObject {
    #[serde(rename = "byteSize")]
    byte_size: Option<i64>,
}

#[derive(Deserialize)]
struct RestContent {
    #[serde(rename = "type")]
    kind: String,
    path: String,
    size: i64,
    #[serde(default)]
    content: String,
    #[serde(default)]
    encoding: String,
    html_url: Option<String>,
}

#[derive(Deserialize)]
struct RestRelease {
    name: Option<String>,
    tag_name: String,
    published_at: Option<String>,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct TagNode {
    name: String,
    target: Option<TagTarget>,
}

#[derive(Deserialize)]
struct TagTarget {
    oid: String,
    #[serde(rename = "committedDate")]
    committed_date: Option<String>,
    // An annotated tag's commit.
    target: Option<Box<TagTarget>>,
}

fn commit_info(commit: RestCommit) -> CommitInfo {
    CommitInfo {
        title: commit.title(),
        author: commit.author(),
        authored_at: commit.authored_at(),
        message: commit.commit.message,
        sha: commit.sha,
        url: commit.html_url,
    }
}

fn entry_kind(kind: &str, symlink: bool) -> EntryKind {
    match kind {
        "tree" => EntryKind::Dir,
        "commit" => EntryKind::Submodule,
        _ if symlink => EntryKind::Symlink,
        _ => EntryKind::File,
    }
}

fn encoded(value: &str) -> String {
    utf8_percent_encode(value, QUERY_VALUE).to_string()
}

// The file's extension, lower-cased.
fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

// What a file's bytes are shown as.
fn classify(path: &str, bytes: Vec<u8>) -> (FileKind, Option<String>, Option<Vec<u8>>) {
    let extension = extension(path);
    if IMAGES.contains(&extension.as_str()) {
        return (FileKind::Image, None, Some(bytes));
    }
    if bytes.contains(&0) {
        return (FileKind::Binary, None, None);
    }
    match String::from_utf8(bytes) {
        Ok(text) if MARKDOWN.contains(&extension.as_str()) => {
            (FileKind::Markdown, Some(text), None)
        }
        Ok(text) => (FileKind::Text, Some(text), None),
        Err(_) => (FileKind::Binary, None, None),
    }
}

impl GitHubLive<'_> {
    // `branch` a branch name or sha; `page` from 1, `COMMITS_PAGE` a page, newest first.
    pub fn commits(
        &self,
        repo: &RepoName,
        branch: &str,
        page: u64,
    ) -> Result<CommitPage, ApiError> {
        let listed: Vec<RestCommit> = self.get(format!(
            "/repos/{repo}/commits?sha={}&per_page={COMMITS_PAGE}&page={page}",
            encoded(branch),
        ))?;
        Ok(CommitPage {
            more: listed.len() == COMMITS_PAGE,
            commits: listed.into_iter().map(commit_info).collect(),
        })
    }

    // One commit with its changed files' diffs (GitHub's first 300).
    pub fn commit(&self, repo: &RepoName, sha: &str) -> Result<CommitDetail, ApiError> {
        let found: RestCommitDetail =
            self.get(format!("/repos/{repo}/commits/{}", branch_path(sha)))?;
        let stats = found.stats.unwrap_or(Stats {
            additions: 0,
            deletions: 0,
        });
        Ok(CommitDetail {
            info: commit_info(found.commit),
            parents: found.parents.into_iter().map(|parent| parent.sha).collect(),
            additions: stats.additions,
            deletions: stats.deletions,
            files: found.files.into_iter().map(diff_file).collect(),
        })
    }

    // The whole tree of `branch`; one folder when `path` is given or the tree is too big for
    // GitHub to list whole (then the root's).
    pub fn tree(
        &self,
        repo: &RepoName,
        branch: &str,
        path: Option<&str>,
    ) -> Result<CodeTree, ApiError> {
        let folder = path.map(|path| path.trim_matches('/')).unwrap_or_default();
        let (sha, children) = self.folder(repo, branch, folder)?;
        if path.is_some() {
            return Ok(CodeTree {
                sha,
                truncated: false,
                entries: children,
            });
        }
        let whole: RestTree = self.get(format!("/repos/{repo}/git/trees/{sha}?recursive=1"))?;
        if whole.truncated {
            return Ok(CodeTree {
                sha,
                truncated: true,
                entries: children,
            });
        }
        let entries = whole
            .tree
            .into_iter()
            .map(|entry| TreeEntry {
                kind: entry_kind(&entry.kind, entry.mode == "120000"),
                size: entry.size.filter(|_| entry.kind == "blob"),
                path: entry.path,
            })
            .collect();
        Ok(CodeTree {
            sha: whole.sha,
            truncated: false,
            entries,
        })
    }

    // One folder's tree sha and children, by `branch:path` so slashed branch names resolve.
    fn folder(
        &self,
        repo: &RepoName,
        branch: &str,
        folder: &str,
    ) -> Result<(String, Vec<TreeEntry>), ApiError> {
        let variables = json!({
            "owner": repo.owner(),
            "name": repo.name(),
            "expression": format!("{branch}:{folder}"),
        });
        let data = self.graphql(FOLDER, variables)?;
        let object = &data["repository"]["object"];
        // Null for a missing branch or path; no `oid` for a file.
        if object.get("oid").is_none() {
            return Err(ApiError::Refused {
                status: 404,
                message: format!("No folder {folder} on {branch}."),
            });
        }
        let tree: FolderTree = decode(object.clone())?;
        let entries = tree
            .entries
            .into_iter()
            .map(|entry| TreeEntry {
                path: match folder {
                    "" => entry.name,
                    _ => format!("{folder}/{}", entry.name),
                },
                kind: entry_kind(&entry.kind, entry.mode == SYMLINK_MODE),
                size: entry
                    .object
                    .and_then(|object| object.byte_size)
                    .filter(|_| entry.kind == "blob"),
            })
            .collect();
        Ok((tree.oid, entries))
    }

    // One file at `branch`, decoded; over `FILE_LIMIT` it is only linked.
    pub fn file(&self, repo: &RepoName, branch: &str, path: &str) -> Result<FileContent, ApiError> {
        let answer = self.send(&ApiRequest::get(format!(
            "/repos/{repo}/contents/{}?ref={}",
            branch_path(path.trim_matches('/')),
            encoded(branch),
        )))?;
        if answer.is_array() {
            return Err(ApiError::Refused {
                status: 422,
                message: "That’s a folder, not a file.".to_owned(),
            });
        }
        let found: RestContent = decode(answer)?;
        let url = found.html_url.unwrap_or_default();
        let shown = |kind, text, bytes| FileContent {
            path: found.path.clone(),
            size: found.size,
            kind,
            text,
            bytes,
            url: url.clone(),
        };
        if found.kind != "file" {
            return Ok(shown(FileKind::Binary, None, None));
        }
        if found.size > FILE_LIMIT || found.encoding != "base64" {
            return Ok(shown(FileKind::TooLarge, None, None));
        }
        let packed: String = found.content.split_whitespace().collect();
        let bytes = STANDARD
            .decode(packed)
            .map_err(|error| ApiError::Invalid(format!("a file's base64: {error}")))?;
        let (kind, text, bytes) = classify(&found.path, bytes);
        Ok(shown(kind, text, bytes))
    }

    // Newest first, the first `RELEASES_PAGE`.
    pub fn releases(&self, repo: &RepoName) -> Result<Vec<ReleaseInfo>, ApiError> {
        let listed: Vec<RestRelease> =
            self.get(format!("/repos/{repo}/releases?per_page={RELEASES_PAGE}"))?;
        Ok(listed
            .into_iter()
            .map(|release| ReleaseInfo {
                name: release
                    .name
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| release.tag_name.clone()),
                tag: release.tag_name,
                published_at: release.published_at.filter(|_| !release.draft),
                draft: release.draft,
                prerelease: release.prerelease,
                notes: release.body.unwrap_or_default(),
                url: release.html_url,
                assets: release.assets,
            })
            .collect())
    }

    // Newest commit first, the first `TAG_LIMIT`, with their commits' dates in one call.
    pub fn tags(&self, repo: &RepoName) -> Result<Vec<TagInfo>, ApiError> {
        let variables = json!({ "owner": repo.owner(), "name": repo.name(), "first": TAG_LIMIT });
        let data = self.graphql(TAGS, variables)?;
        if data["repository"].is_null() {
            return Err(ApiError::Refused {
                status: 404,
                message: "Not Found".to_owned(),
            });
        }
        let nodes = data["repository"]["refs"]["nodes"].clone();
        let nodes: Vec<TagNode> = decode(if nodes.is_null() {
            Value::Array(Vec::new())
        } else {
            nodes
        })?;
        Ok(nodes
            .into_iter()
            .filter_map(|node| {
                let target = node.target?;
                let commit = match target.target {
                    Some(inner) => *inner,
                    None => target,
                };
                Some(TagInfo {
                    name: node.name,
                    sha: commit.oid,
                    date: commit.committed_date,
                })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_show_by_extension_and_content() {
        let text = |path: &str, bytes: &[u8]| classify(path, bytes.to_vec()).0;
        assert_eq!(text("README.md", b"# Hi"), FileKind::Markdown);
        assert_eq!(text("docs/Guide.MARKDOWN", b"# Hi"), FileKind::Markdown);
        assert_eq!(text("src/main.rs", b"fn main() {}"), FileKind::Text);
        assert_eq!(text("Makefile", b"all:"), FileKind::Text);
        assert_eq!(
            text("logo.PNG", &[0x89, b'P', b'N', b'G', 0]),
            FileKind::Image
        );
        assert_eq!(text("data.bin", &[1, 0, 2]), FileKind::Binary);
        assert_eq!(text("latin1.txt", &[0xe9, 0x41]), FileKind::Binary);
        assert_eq!(text("notes.md", &[0xff, 0xfe]), FileKind::Binary);
    }

    #[test]
    fn extensions_come_from_the_name_not_a_dotted_folder() {
        assert_eq!(extension("v1.2/README"), "");
        assert_eq!(extension("a/b.tar.GZ"), "gz");
        assert_eq!(extension(".gitignore"), "gitignore");
    }
}
