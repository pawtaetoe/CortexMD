// A repository's code read live from GitHub with the work token (github-web plan, Code):
// commits, the file tree, one file, releases and tags, read-only; and branch create and
// delete. Never kept in the mirror; offline is SERVER_OFFLINE. The diff types serve pull
// request files too.

use std::sync::Arc;

use app_core::github_sync;
use serde::Deserialize;

use crate::api::app::{BridgeError, CortexApp};
use crate::api::github_live::BranchInfo;
use crate::core_calls::{on_runtime, typed};

// `kind` context, add, del or note ("No newline at end of file", without its backslash);
// `old` and `new` the line's numbers, None on the side it isn't on; `text` without the
// leading +, - or space. Not `DiffLine`: codegen names types by name alone, and the page
// history's `spaces::DiffLine` has that one.
#[derive(Clone, Deserialize)]
pub struct CodeDiffLine {
    pub kind: String,
    pub old: Option<i64>,
    pub new: Option<i64>,
    pub text: String,
}

// `header` as `@@ -1,4 +1,6 @@ fn x`.
#[derive(Clone, Deserialize)]
pub struct DiffHunk {
    pub header: String,
    pub lines: Vec<CodeDiffLine>,
}

// - `old_path`: set when renamed or copied.
// - `status`: added, removed, modified, renamed, copied or changed.
// - `binary` and `too_large`: why there are no hunks; link to `url` on github.com.
// - `line_count`: the rows the hunks hold, for the 400-line fold.
#[derive(Clone, Deserialize)]
pub struct DiffFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: String,
    pub additions: i64,
    pub deletions: i64,
    pub binary: bool,
    pub too_large: bool,
    pub line_count: i64,
    pub hunks: Vec<DiffHunk>,
    pub url: String,
}

// `title`: the message's first line.
#[derive(Clone, Deserialize)]
pub struct CommitInfo {
    pub sha: String,
    pub title: String,
    pub message: String,
    pub author: Option<String>,
    pub authored_at: String,
    pub url: String,
}

// 30 a page; `more` when a later page may hold more.
#[derive(Clone, Deserialize)]
pub struct CommitPage {
    pub commits: Vec<CommitInfo>,
    pub more: bool,
}

#[derive(Clone, Deserialize)]
pub struct CommitDetail {
    pub info: CommitInfo,
    pub parents: Vec<String>,
    pub additions: i64,
    pub deletions: i64,
    pub files: Vec<DiffFile>,
}

// `path` from the repository root; `kind` file, dir, symlink or submodule; `size` files only.
#[derive(Clone, Deserialize)]
pub struct TreeEntry {
    pub path: String,
    pub kind: String,
    pub size: Option<i64>,
}

// The whole tree when not `truncated`; when truncated, or when a path was given, only that
// folder's children, so folders open one at a time.
#[derive(Clone, Deserialize)]
pub struct CodeTree {
    pub sha: String,
    pub truncated: bool,
    pub entries: Vec<TreeEntry>,
}

// `kind` text, markdown, image, binary or too_large (over 1 MB); `text` for text and
// markdown, `bytes` for an image; `url` the file on github.com.
#[derive(Clone)]
pub struct FileContent {
    pub path: String,
    pub size: i64,
    pub kind: String,
    pub text: Option<String>,
    pub bytes: Option<Vec<u8>>,
    pub url: String,
}

#[derive(Clone, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub size: i64,
    pub url: String,
}

// `name` the tag when it has none; `published_at` None for a draft; `notes` markdown.
#[derive(Clone, Deserialize)]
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
#[derive(Clone, Deserialize)]
pub struct TagInfo {
    pub name: String,
    pub sha: String,
    pub date: Option<String>,
}

// Moved field by field, so an image's bytes aren't copied through JSON.
fn file_content(found: github_sync::FileContent) -> Result<FileContent, BridgeError> {
    Ok(FileContent {
        kind: typed(found.kind)?,
        path: found.path,
        size: found.size,
        text: found.text,
        bytes: found.bytes,
        url: found.url,
    })
}

impl CortexApp {
    // `branch` a branch name or sha; `page` from 1.
    pub async fn github_commits(
        &self,
        repo: String,
        branch: String,
        page: i64,
    ) -> Result<CommitPage, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_commits(repo, branch, page).await?) }).await
    }

    pub async fn github_commit(
        &self,
        repo: String,
        sha: String,
    ) -> Result<CommitDetail, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_commit(repo, sha).await?) }).await
    }

    // `path` None for the whole tree; Some("src/ui") for one folder.
    pub async fn github_tree(
        &self,
        repo: String,
        branch: String,
        path: Option<String>,
    ) -> Result<CodeTree, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_tree(repo, branch, path).await?) }).await
    }

    pub async fn github_file(
        &self,
        repo: String,
        branch: String,
        path: String,
    ) -> Result<FileContent, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { file_content(app.github_file(repo, branch, path).await?) }).await
    }

    // Newest first, the first 30.
    pub async fn github_releases(&self, repo: String) -> Result<Vec<ReleaseInfo>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_releases(repo).await?) }).await
    }

    // Newest commit first, the first 50.
    pub async fn github_tags(&self, repo: String) -> Result<Vec<TagInfo>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_tags(repo).await?) }).await
    }

    // Live. `from` a branch name or a full sha (Restore passes the deleted sha); the new
    // branch as github_branches lists it.
    pub async fn github_create_branch(
        &self,
        repo: String,
        name: String,
        from: String,
    ) -> Result<BranchInfo, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { typed(app.github_create_branch(repo, name, from).await?) }).await
    }

    // Live; the sha it pointed at, for Restore. The default and protected branches are
    // refused with POLICY_DENIED in words.
    pub async fn github_delete_branch(
        &self,
        repo: String,
        name: String,
    ) -> Result<String, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move { Ok(app.github_delete_branch(repo, name).await?) }).await
    }
}

#[cfg(test)]
mod tests {
    use app_core::github_sync::{FileContent, FileKind, parse_patch};

    use crate::api::github::tests::{code, with_vault};
    use crate::runtime::runtime;

    #[test]
    fn without_a_token_code_calls_say_so_and_bad_input_is_refused_first() {
        let dir = tempfile::tempdir().unwrap();
        let app = with_vault(dir.path());
        let repo = || "o/r".to_owned();
        runtime().block_on(async {
            let no_token = app.github_releases(repo()).await.err().unwrap();
            assert_eq!(no_token.code, "NOT_FOUND");
            assert!(no_token.message.contains("GitHub token"));
            assert_eq!(code(app.github_tags(repo()).await), "NOT_FOUND");
            assert_eq!(
                code(app.github_tree(repo(), "main".to_owned(), None).await),
                "NOT_FOUND"
            );
            assert_eq!(
                code(app.github_commit(repo(), "abc".to_owned()).await),
                "NOT_FOUND"
            );

            assert_eq!(
                code(app.github_commits(repo(), "main".to_owned(), 0).await),
                "PATH_INVALID"
            );
            assert_eq!(
                code(app.github_commits(repo(), " ".to_owned(), 1).await),
                "PATH_INVALID"
            );
            let folder = app.github_file(repo(), "main".to_owned(), "/".to_owned());
            assert_eq!(code(folder.await), "PATH_INVALID");
            // No token, so no login: the repository is read-only until switched.
            let locked = app.github_delete_branch(repo(), "b".to_owned());
            assert_eq!(code(locked.await), "READ_ONLY");
            app.github_set_always_editable(repo(), true).await.unwrap();
            let named = app.github_create_branch(repo(), "a..b".to_owned(), "main".to_owned());
            assert_eq!(code(named.await), "PATH_INVALID");
            let named = app.github_delete_branch(repo(), "-x".to_owned());
            assert_eq!(code(named.await), "PATH_INVALID");
            assert_eq!(
                code(app.github_releases("o r".to_owned()).await),
                "PATH_INVALID"
            );
        });
    }

    #[test]
    fn diffs_read_as_the_bridge_types() {
        let hunks: Vec<super::DiffHunk> = crate::core_calls::typed(parse_patch(
            "@@ -1 +1 @@\n-a\n+b\n\\ No newline at end of file",
        ))
        .ok()
        .unwrap();

        let kinds: Vec<&str> = hunks[0]
            .lines
            .iter()
            .map(|line| line.kind.as_str())
            .collect();
        assert_eq!(kinds, ["del", "add", "note"]);
        assert_eq!(hunks[0].lines[1].new, Some(1));
        assert_eq!(hunks[0].lines[1].old, None);
    }

    #[test]
    fn a_file_keeps_its_bytes_and_names_its_kind() {
        let found = FileContent {
            path: "logo.png".to_owned(),
            size: 3,
            kind: FileKind::TooLarge,
            text: None,
            bytes: Some(vec![1, 2, 3]),
            url: "https://github.com/o/r/blob/main/logo.png".to_owned(),
        };

        let shown = super::file_content(found).ok().unwrap();

        assert_eq!(shown.kind, "too_large");
        assert_eq!(shown.bytes, Some(vec![1, 2, 3]));
    }
}
