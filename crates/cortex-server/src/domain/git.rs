// The `git` command line, run on each vault's own repository (docs/02 §5). The server
// shells out rather than linking libgit2: the image has git and OpenSSH, which push with a
// mounted deploy key and known_hosts as any admin would, with no SSH or TLS stack in this
// binary to build and patch.

use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use thiserror::Error;

use crate::domain::staging::{ACTOR_TRAILER, USER_TRAILER};

// Commits a history page lists (docs/02 §1).
pub const HISTORY_PAGE: usize = 50;
// The branch every vault repository commits to and pushes.
const BRANCH: &str = "main";
// Who records each commit; the author is the user or their agent.
const COMMITTER_NAME: &str = "CortexMD";
const COMMITTER_EMAIL: &str = "server@cortexmd.invalid";

#[derive(Debug, Error)]
pub enum GitError {
    #[error("git {command} failed: {stderr}")]
    Failed { command: String, stderr: String },
    #[error("git {0} timed out")]
    TimedOut(String),
    #[error("git output was not understood: {0}")]
    Unparsed(String),
    #[error("couldn't run git: {0}")]
    Io(#[from] io::Error),
}

pub type GitResult<T> = Result<T, GitError>;

// A changed entry in the working tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusEntry {
    pub path: String,
    pub deleted: bool,
}

// One commit touching a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub commit: String,
    pub time: i64,
    pub author: String,
}

// One commit of a whole vault, with who made it as its trailers say (none on commits made
// before they were written).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitChanges {
    pub commit: String,
    pub time: i64,
    pub author: String,
    pub user: Option<String>,
    pub actor: Option<String>,
    pub files: Vec<ChangedFile>,
}

// A file as one commit left it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub deleted: bool,
}

pub struct Git {
    // `GIT_SSH_COMMAND` for pushes: the deploy key if one is mounted, never a prompt.
    ssh_command: String,
}

impl Git {
    // `ssh_key`: the backup deploy key; `known_hosts`: where hosts seen first are kept.
    pub fn new(ssh_key: Option<&Path>, known_hosts: &Path) -> Self {
        let mut ssh_command = format!(
            "ssh -o BatchMode=yes -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile={}",
            shell_quote(known_hosts),
        );
        if let Some(key) = ssh_key {
            ssh_command.push_str(&format!(" -o IdentitiesOnly=yes -i {}", shell_quote(key)));
        }
        Self { ssh_command }
    }

    // A `git` command on `repo`, reading no system or user config, so hooks, signing or
    // aliases set elsewhere never apply.
    fn command(&self, repo: &Path) -> Command {
        let mut command = Command::new("git");
        command
            .arg("-C")
            .arg(repo)
            .arg("--literal-pathspecs")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", null_device())
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null());
        command
    }

    // Makes `repo` a repository on `main` if it isn't one, never tracking `.cortex/`.
    pub fn init(&self, repo: &Path) -> GitResult<()> {
        if repo.join(".git").exists() {
            return Ok(());
        }
        run(
            self.command(repo).args(["init", "-q", "-b", BRANCH]),
            "init",
        )?;
        let exclude = repo.join(".git").join("info");
        std::fs::create_dir_all(&exclude)?;
        std::fs::write(exclude.join("exclude"), ".cortex/\n")?;
        Ok(())
    }

    // Every changed or untracked file, renames as a delete and an add.
    pub fn status(&self, repo: &Path) -> GitResult<Vec<StatusEntry>> {
        let output = run(
            self.command(repo).args([
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--no-renames",
            ]),
            "status",
        )?;
        parse_status(&output.stdout)
    }

    // Stages `paths` as they are now, deletions included.
    pub fn add(&self, repo: &Path, paths: &[String]) -> GitResult<()> {
        let mut list = Vec::new();
        for path in paths {
            list.extend_from_slice(path.as_bytes());
            list.push(0);
        }
        let mut command = self.command(repo);
        command.args(["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"]);
        run_with_input(&mut command, &list, "add")?;
        Ok(())
    }

    // Commits what is staged as `author` (`Name <email>`); false if nothing was staged.
    pub fn commit(&self, repo: &Path, author: &str, message: &str) -> GitResult<bool> {
        let staged = self
            .command(repo)
            .args(["diff", "--cached", "--quiet"])
            .status()?;
        if staged.success() {
            return Ok(false);
        }
        run(
            self.command(repo)
                .args(["-c", &format!("user.name={COMMITTER_NAME}")])
                .args(["-c", &format!("user.email={COMMITTER_EMAIL}")])
                .args([
                    "commit",
                    "-q",
                    "--no-verify",
                    "--author",
                    author,
                    "-m",
                    message,
                ]),
            "commit",
        )?;
        Ok(true)
    }

    // Up to a page of commits touching `path`, newest first, older than `before` if given,
    // and whether more follow. `before` must be a full or abbreviated commit id.
    pub fn log(
        &self,
        repo: &Path,
        path: &str,
        before: Option<&str>,
    ) -> GitResult<(Vec<LogEntry>, bool)> {
        if !self.has_commits(repo)? {
            return Ok((Vec::new(), false));
        }
        let start = before.unwrap_or("HEAD");
        let output = run(
            self.command(repo)
                .args(["log", "-z", "--format=%H%x1f%at%x1f%an"])
                .arg(format!("--max-count={}", HISTORY_PAGE + 2))
                .arg(start)
                .args(["--", path]),
            "log",
        )?;
        let mut entries = parse_log(&output.stdout)?;
        if let Some(before) = before
            && entries
                .first()
                .is_some_and(|entry| entry.commit.starts_with(before))
        {
            entries.remove(0);
        }
        let more = entries.len() > HISTORY_PAGE;
        entries.truncate(HISTORY_PAGE);
        Ok((entries, more))
    }

    // Each of `paths`' commits since it was last missing, newest first; none for a path the
    // newest commit lacks. A merge counts as one commit, by what it changed on `main`. With
    // `oldest`, only commits from that one on are read.
    pub fn log_since_missing(
        &self,
        repo: &Path,
        paths: &[String],
        oldest: Option<&str>,
    ) -> GitResult<HashMap<String, Vec<LogEntry>>> {
        if paths.is_empty() || !self.has_commits(repo)? {
            return Ok(HashMap::new());
        }
        // Its parents, if any, are left out with all before them.
        let before = oldest.map(|oldest| format!("^{oldest}^@"));
        let output = run(
            self.command(repo)
                .args(["log", "-z", "--first-parent", "-m"])
                .args(["--name-status", "--no-renames"])
                .args(["--format=%x1e%H%x1f%at%x1f%an", "HEAD"])
                .args(before)
                .arg("--")
                .args(paths),
            "log",
        )?;
        parse_since_missing(&output.stdout)
    }

    // Takes `paths` out of the index, though their files may be there; ones it lacks are
    // passed over.
    pub fn unstage(&self, repo: &Path, paths: &[String]) -> GitResult<()> {
        let list: Vec<u8> = paths
            .iter()
            .flat_map(|path| path.bytes().chain([0]))
            .collect();
        let mut command = self.command(repo);
        command.args(["update-index", "--force-remove", "-z", "--stdin"]);
        run_with_input(&mut command, &list, "update-index")?;
        Ok(())
    }

    // Up to `count` commits newest first, older than `before` if given, each with the files it
    // touched and its `Cortex-User`/`Cortex-Actor` trailers. With `under` (literal paths, each a
    // file or a folder), only commits touching them, listing only their files.
    pub fn changes(
        &self,
        repo: &Path,
        before: Option<&str>,
        count: usize,
        under: &[String],
    ) -> GitResult<Vec<CommitChanges>> {
        if !self.has_commits(repo)? {
            return Ok(Vec::new());
        }
        let format = format!(
            "--format=%x1e%H%x1f%at%x1f%an%x1f%(trailers:key={USER_TRAILER},valueonly,separator=)%x1f%(trailers:key={ACTOR_TRAILER},valueonly,separator=)"
        );
        let output = run(
            self.command(repo)
                .args(["log", "-z", "--name-status", "--no-renames"])
                .arg(format)
                .arg(format!("--max-count={}", count + 1))
                .arg(before.unwrap_or("HEAD"))
                .arg("--")
                .args(under),
            "log",
        )?;
        let mut commits = parse_changes(&output.stdout)?;
        if let Some(before) = before
            && commits
                .first()
                .is_some_and(|commit| commit.commit.starts_with(before))
        {
            commits.remove(0);
        }
        commits.truncate(count);
        Ok(commits)
    }

    // The bytes of `path` at each `commit`, `None` where it doesn't exist.
    pub fn blobs(
        &self,
        repo: &Path,
        path: &str,
        commits: &[&str],
    ) -> GitResult<Vec<Option<Vec<u8>>>> {
        if commits.is_empty() {
            return Ok(Vec::new());
        }
        let mut input = Vec::new();
        for commit in commits {
            input.extend_from_slice(format!("{commit}:{path}\n").as_bytes());
        }
        let mut command = self.command(repo);
        command.args(["cat-file", "--batch"]);
        let output = run_with_input(&mut command, &input, "cat-file")?;
        parse_batch(&output.stdout, commits.len())
    }

    // Pushes `main` to `url`, giving up after `timeout`.
    pub async fn push(&self, repo: &Path, url: &str, timeout: Duration) -> GitResult<()> {
        let mut command = tokio::process::Command::from(self.command(repo));
        command
            .env("GIT_SSH_COMMAND", &self.ssh_command)
            .args(["push", "-q", "--end-of-options", url])
            .arg(format!("{BRANCH}:refs/heads/{BRANCH}"))
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let output = tokio::time::timeout(timeout, command.output())
            .await
            .map_err(|_| GitError::TimedOut("push".to_owned()))??;
        check(output, "push").map(drop)
    }

    fn has_commits(&self, repo: &Path) -> GitResult<bool> {
        if !repo.join(".git").exists() {
            return Ok(false);
        }
        let status = self
            .command(repo)
            .args(["rev-parse", "--verify", "-q", "HEAD"])
            .stdout(Stdio::null())
            .status()?;
        Ok(status.success())
    }
}

fn run(command: &mut Command, name: &str) -> GitResult<Output> {
    check(command.stderr(Stdio::piped()).output()?, name)
}

fn run_with_input(command: &mut Command, input: &[u8], name: &str) -> GitResult<Output> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // Written on its own thread, so a full stdout pipe can't deadlock against stdin.
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let input = input.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let output = child.wait_with_output()?;
    writer
        .join()
        .map_err(|_| io::Error::other("stdin writer panicked"))??;
    check(output, name)
}

fn check(output: Output, name: &str) -> GitResult<Output> {
    if output.status.success() {
        Ok(output)
    } else {
        Err(GitError::Failed {
            command: name.to_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        })
    }
}

// `XY path\0` records; with `--no-renames` none carries a second path.
fn parse_status(stdout: &[u8]) -> GitResult<Vec<StatusEntry>> {
    stdout
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .map(|record| {
            let text = String::from_utf8_lossy(record);
            if record.len() < 4 || record[2] != b' ' {
                return Err(GitError::Unparsed(text.into_owned()));
            }
            Ok(StatusEntry {
                path: String::from_utf8_lossy(&record[3..]).into_owned(),
                deleted: record[0] == b'D' || record[1] == b'D',
            })
        })
        .collect()
}

// `%H\x1f%at\x1f%an` records, NUL-separated.
fn parse_log(stdout: &[u8]) -> GitResult<Vec<LogEntry>> {
    String::from_utf8_lossy(stdout)
        .split('\0')
        .map(|record| record.trim_start_matches('\n'))
        .filter(|record| !record.is_empty())
        .map(parse_entry)
        .collect()
}

fn parse_entry(record: &str) -> GitResult<LogEntry> {
    let mut fields = record.split('\x1f');
    let (Some(commit), Some(time), Some(author), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(GitError::Unparsed(record.to_owned()));
    };
    Ok(LogEntry {
        commit: commit.to_owned(),
        time: time
            .parse()
            .map_err(|_| GitError::Unparsed(record.to_owned()))?,
        author: author.to_owned(),
    })
}

// `log_since_missing` records, newest first: `\x1e`, the entry, then a status and a path for
// each file, all ended by NUL.
fn parse_since_missing(stdout: &[u8]) -> GitResult<HashMap<String, Vec<LogEntry>>> {
    let mut kept: HashMap<String, Vec<LogEntry>> = HashMap::new();
    let mut missing = HashSet::new();
    for record in String::from_utf8_lossy(stdout).split('\x1e').skip(1) {
        let mut fields = record
            .split('\0')
            .map(|field| field.trim_start_matches('\n'))
            .filter(|field| !field.is_empty());
        let entry = parse_entry(fields.next().unwrap_or_default())?;
        while let Some(status) = fields.next() {
            let path = fields
                .next()
                .ok_or_else(|| GitError::Unparsed(record.to_owned()))?;
            if status == "D" {
                missing.insert(path.to_owned());
            } else if !missing.contains(path) {
                kept.entry(path.to_owned()).or_default().push(entry.clone());
            }
        }
    }
    Ok(kept)
}

// `changes` records: `\x1e` then `%H\x1f%at\x1f%an\x1f<user>\x1f<actor>`, then a status and a
// path for each file, each ended by NUL (or a newline, which vault paths never hold).
fn parse_changes(stdout: &[u8]) -> GitResult<Vec<CommitChanges>> {
    String::from_utf8_lossy(stdout)
        .split('\x1e')
        .filter(|record| !record.trim().is_empty())
        .map(|record| {
            let end = record.find(['\0', '\n']).unwrap_or(record.len());
            let (header, rest) = record.split_at(end);
            let fields: Vec<&str> = header.split('\x1f').map(str::trim).collect();
            let [commit, time, author, user, actor] = fields.as_slice() else {
                return Err(GitError::Unparsed(header.to_owned()));
            };
            let given = |value: &str| (!value.is_empty()).then(|| value.to_owned());
            let listed: Vec<&str> = rest
                .split(['\0', '\n'])
                .filter(|field| !field.is_empty())
                .collect();
            let (files, []) = listed.as_chunks::<2>() else {
                return Err(GitError::Unparsed(record.to_owned()));
            };
            Ok(CommitChanges {
                commit: (*commit).to_owned(),
                time: time
                    .parse()
                    .map_err(|_| GitError::Unparsed(header.to_owned()))?,
                author: (*author).to_owned(),
                user: given(user),
                actor: given(actor),
                files: files
                    .iter()
                    .map(|[status, path]| ChangedFile {
                        path: (*path).to_owned(),
                        deleted: *status == "D",
                    })
                    .collect(),
            })
        })
        .collect()
}

// `cat-file --batch` answers: `<oid> <type> <size>\n<bytes>\n`, or `<name> missing\n`.
fn parse_batch(mut stdout: &[u8], expected: usize) -> GitResult<Vec<Option<Vec<u8>>>> {
    let unparsed = || GitError::Unparsed("cat-file --batch".to_owned());
    let mut blobs = Vec::with_capacity(expected);
    for _ in 0..expected {
        let end = stdout
            .iter()
            .position(|byte| *byte == b'\n')
            .ok_or_else(unparsed)?;
        let header = String::from_utf8_lossy(&stdout[..end]).into_owned();
        stdout = &stdout[end + 1..];
        // The name echoed back may hold spaces, so these are matched first.
        if header.ends_with(" missing") || header.ends_with(" ambiguous") {
            blobs.push(None);
            continue;
        }
        let fields: Vec<&str> = header.split(' ').collect();
        let [_, kind, size] = fields.as_slice() else {
            return Err(unparsed());
        };
        let size: usize = size.parse().map_err(|_| unparsed())?;
        let bytes = stdout.get(..size).ok_or_else(unparsed)?;
        // A tree or other object at that path is not a note version.
        blobs.push((*kind == "blob").then(|| bytes.to_vec()));
        stdout = stdout.get(size + 1..).ok_or_else(unparsed)?;
    }
    Ok(blobs)
}

// Whether `value` can be a commit id: 4 to 64 lowercase hex digits, never an option.
pub fn is_commit_id(value: &str) -> bool {
    (4..=64).contains(&value.len())
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

fn null_device() -> PathBuf {
    PathBuf::from(if cfg!(windows) { "NUL" } else { "/dev/null" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_records_parse_with_deletions() {
        let parsed = parse_status(b"?? notes/a.md\0 D old.md\0M  b c.md\0").unwrap();
        assert_eq!(
            parsed,
            vec![
                StatusEntry {
                    path: "notes/a.md".to_owned(),
                    deleted: false,
                },
                StatusEntry {
                    path: "old.md".to_owned(),
                    deleted: true,
                },
                StatusEntry {
                    path: "b c.md".to_owned(),
                    deleted: false,
                },
            ],
        );
        assert!(parse_status(b"garbage\0").is_err());
    }

    #[test]
    fn batch_answers_parse_blobs_and_missing_paths() {
        let out = b"abc blob 3\nhi\n\n123:a b.md missing\nfff tree 4\nxxxx\n";
        assert_eq!(
            parse_batch(out, 3).unwrap(),
            vec![Some(b"hi\n".to_vec()), None, None],
        );
        assert!(parse_batch(b"abc blob 10\nshort\n", 1).is_err());
    }

    // Commits `a b.md` as `text`, or without it.
    fn commit_page(git: &Git, repo: &Path, text: Option<&str>) {
        let page = repo.join("a b.md");
        match text {
            Some(text) => std::fs::write(page, text).unwrap(),
            None => std::fs::remove_file(page).unwrap(),
        }
        git.add(repo, &["a b.md".to_owned()]).unwrap();
        assert!(git.commit(repo, "alice <a@example.com>", "Save").unwrap());
    }

    #[test]
    fn a_walk_from_the_oldest_change_reads_none_before_it_but_every_deletion_since() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        let git = Git::new(None, Path::new("/unused"));
        git.init(repo).unwrap();
        let since_missing = |oldest: Option<&str>| -> Vec<String> {
            let paths = ["a b.md".to_owned()];
            let mut logs = git.log_since_missing(repo, &paths, oldest).unwrap();
            let log = logs.remove("a b.md").unwrap_or_default();
            log.into_iter().map(|entry| entry.commit).collect()
        };
        for text in ["one", "two", "three"] {
            commit_page(&git, repo, Some(text));
        }
        let all = since_missing(None);
        assert_eq!(all.len(), 3);
        assert_eq!(since_missing(Some(&all[1])), all[..2]);
        // The first commit has none before it.
        assert_eq!(since_missing(Some(&all[2])), all);

        commit_page(&git, repo, None);
        assert!(since_missing(Some(&all[1])).is_empty());
        commit_page(&git, repo, Some("four"));
        let back = since_missing(Some(&all[1]));
        assert_eq!(back.len(), 1);
        assert!(!all.contains(&back[0]));
    }

    #[test]
    fn a_page_missing_on_main_starts_over_whatever_a_merge_brings_in() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        let git = Git::new(None, Path::new("/unused"));
        git.init(repo).unwrap();
        let commit = |text: Option<&str>| commit_page(&git, repo, text);
        let run_git = |args: &[&str]| {
            let mut command = git.command(repo);
            command.args(["-c", "user.name=a", "-c", "user.email=a@example.com"]);
            run(command.args(args), "test").unwrap();
        };
        let since_missing = || {
            let paths = ["a b.md".to_owned()];
            let mut logs = git.log_since_missing(repo, &paths, None).unwrap();
            logs.remove("a b.md").unwrap_or_default().len()
        };
        assert_eq!(since_missing(), 0);
        commit(Some("one"));
        commit(Some("two"));
        assert_eq!(since_missing(), 2);

        run_git(&["checkout", "-q", "-b", "side"]);
        commit(Some("three"));
        run_git(&["checkout", "-q", BRANCH]);
        commit(None);
        assert_eq!(since_missing(), 0);

        run_git(&["merge", "-q", "--no-commit", "-s", "ours", "side"]);
        run_git(&["checkout", "-q", "side", "--", "a b.md"]);
        run_git(&["commit", "-q", "-m", "Merge"]);
        // The merge itself, not the side's three versions.
        assert_eq!(since_missing(), 1);
    }

    #[test]
    fn commit_ids_are_short_lowercase_hex_only() {
        assert!(is_commit_id("abcd"));
        assert!(is_commit_id(&"a".repeat(40)));
        for bad in [
            "",
            "abc",
            "ABCD",
            "--all",
            "HEAD",
            "abcd~1",
            &"a".repeat(65),
        ] {
            assert!(!is_commit_id(bad), "{bad}");
        }
    }

    #[test]
    fn ssh_command_quotes_paths() {
        let git = Git::new(
            Some(Path::new("/keys/it's")),
            Path::new("/data/ssh/known_hosts"),
        );
        assert!(git.ssh_command.contains(r"-i '/keys/it'\''s'"));
        assert!(
            git.ssh_command
                .contains("UserKnownHostsFile='/data/ssh/known_hosts'")
        );
    }
}
