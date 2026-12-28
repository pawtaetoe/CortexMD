// What the window asks of the GitHub Work tier (docs/04 §2–§4): Settings → GitHub, the
// Issues view from this device's mirror, and writes queued until the next refresh. Issues
// are named `owner/repo#12`, or `owner/repo#local-<uuid>` until GitHub numbers them.
import '../rust/api/app.dart';
import '../rust/api/github.dart';
import '../rust/api/github_code.dart';
import '../rust/api/github_live.dart';
import '../rust/api/github_pulls.dart';

abstract interface class GitHubCalls {
  // The token's state (none, saved or session), the repositories mirrored (Local's links then
  // every space's) and Local's links; never the token.
  Future<GitHubSettings> settings();

  // Keeps the work token, never logged; refused in words when it isn't one.
  Future<GitHubSettings> setToken(String token);

  Future<GitHubSettings> removeToken();

  // Links `repos` to `section` (`local` or `space:<slug>`); its links after. A bad name is
  // refused in words.
  Future<List<String>> linkRepos(String section, List<String> repos);

  // Unlinks `repo` from `section`; its links after.
  Future<List<String>> unlinkRepo(String section, String repo);

  // The repositories agents may write to.
  Future<GitHubSettings> setAgentRepos(List<String> repos);

  Future<RepoChoices> availableRepos();

  // The read-only lock of each mirrored repository, then of each of `repos` not among them.
  Future<List<RepoLockState>> lockState(List<String> repos);

  // Editable for 30 minutes, or until CortexMD closes.
  Future<RepoLockState> unlock(String repo);

  // Read-only again now.
  Future<RepoLockState> lock(String repo);

  // Settings' "Always editable" switch.
  Future<RepoLockState> setAlwaysEditable(String repo, {required bool always});

  Future<GitHubStatus> status();

  // Sends queued edits and refreshes now.
  Future<GitHubStatus> refresh();

  // The projects linked to any of `repos`, each once. No repositories, none.
  Future<List<IssueProject>> projects(List<String> repos);

  // The issues of `repos`; `state` open, closed or all.
  Future<List<IssueSummary>> issues(List<String> repos, String state, {String? label});

  // A project's items by Status, or with none the open issues of `repos` by label.
  Future<IssueBoard> board(List<String> repos, {String? project});

  // One repository's labels as last mirrored, by name.
  Future<List<IssueLabel>> labels(String repo);

  // The logins assigned on one repository's mirrored issues, each once.
  Future<List<String>> assignees(String repo);

  Future<IssueDetail> issue(String issue);

  Future<QueuedWrite> createIssue(String repo, String title, String body);

  Future<QueuedWrite> editIssue(String issue, IssueEdit edit, String baseUpdatedAt);

  Future<QueuedWrite> comment(String issue, String body);

  Future<QueuedWrite> setStatus(String issue, String project, String? status);

  // Settles a conflicted edit: `mine` sends it again, else it's dropped.
  Future<void> resolve(String opId, {required bool mine});

  // A page titled as the issue, linking back to it.
  Future<LinkedNote> issueNote(String issue);

  // The pull requests of `repos`, newest updated first; `state` open, closed, merged or all.
  // No repositories, none.
  Future<List<PullSummary>> pulls(List<String> repos, String state);

  Future<PullDetail> pull(String pull);

  // Queued; shown pending on the pull request until a refresh sends it.
  Future<QueuedWrite> commentOnPull(String pull, String body);

  // Live from GitHub, so offline it fails with code SERVER_OFFLINE.
  Future<List<BranchInfo>> branches(String repo);

  // The CI runs of `repos`, newest first, with the work token.
  Future<List<RunInfo>> runs(List<String> repos);

  // Phase D: pull requests, runs and branches. Every call here is live: offline it fails with
  // SERVER_OFFLINE, and a token without the permission with POLICY_DENIED in words.

  // What the Merge box needs: the head, the allowed methods and why a merge is blocked.
  Future<PullLive> pullLive(String pull);

  // Opens a pull request of `head` into `base`; its name, e.g. `octo/notes#13`.
  Future<String> createPull(
    String repo,
    String base,
    String head,
    String title,
    String body, {
    required bool draft,
  });

  // The pull request as mirrored after the edit.
  Future<PullDetail> editPull(String pull, PullEdit edit);

  // `method` merge, squash or rebase; `sha` the head the user saw. The pull request after.
  Future<PullDetail> mergePull(
    String pull,
    String method,
    String sha, {
    String? title,
    String? message,
    required bool deleteBranch,
  });

  Future<List<PullCommit>> pullCommits(String pull);

  // The CI runs of the pull request's head.
  Future<List<RunInfo>> pullChecks(String pull);

  Future<List<JobInfo>> runJobs(String repo, int run);

  Future<JobLog> jobLog(String repo, int job);

  Future<void> rerunRun(String repo, int run);

  Future<void> rerunFailedJobs(String repo, int run);

  Future<void> cancelRun(String repo, int run);

  // `from` a branch or a sha.
  Future<BranchInfo> createBranch(String repo, String name, String from);

  // The sha the branch pointed at, for Restore.
  Future<String> deleteBranch(String repo, String name);

  // Phase D: diffs, reviews and code. All live; offline they fail with SERVER_OFFLINE, and a
  // write the token can't make with POLICY_DENIED in words.

  // The files a pull request changes, with their hunks.
  Future<List<DiffFile>> pullFiles(String pull);

  Future<List<LineComment>> lineComments(String pull);

  // One review: `event` APPROVE, REQUEST_CHANGES or COMMENT, with the line comments waiting.
  // This, `lineComment` and `replyLineComment` are refused once another token than that of
  // `signIn` is in use.
  Future<void> reviewPull(
    int signIn,
    String pull,
    String sha,
    String event,
    String body,
    List<NewLineComment> comments,
  );

  // What was written for `pull`'s review on this device and not sent, for the signed-in account.
  Future<KeptReview> reviewNotes(String pull);

  Future<void> keepReviewNote(String account, String pull, ReviewNote note);

  Future<void> dropReviewNote(String account, String pull, String id);

  // "Add single comment", at `sha`, the head the diff was read at.
  Future<LineComment> lineComment(int signIn, String pull, String sha, NewLineComment comment);

  Future<LineComment> replyLineComment(int signIn, String pull, int id, String body);

  // `branch` a branch name or sha; `page` from 1, 30 a page.
  Future<CommitPage> commits(String repo, String branch, int page);

  Future<CommitDetail> commit(String repo, String sha);

  // The whole tree; when it is truncated or `path` is given, that folder's children only.
  Future<CodeTree> tree(String repo, String branch, {String? path});

  Future<FileContent> file(String repo, String branch, String path);

  Future<List<ReleaseInfo>> releases(String repo);

  Future<List<TagInfo>> tags(String repo);
}

class RustGitHubCalls implements GitHubCalls {
  RustGitHubCalls(this._app);

  final CortexApp _app;

  @override
  Future<GitHubSettings> settings() => _app.githubSettings();

  @override
  Future<GitHubSettings> setToken(String token) => _app.githubSetToken(token: token);

  @override
  Future<GitHubSettings> removeToken() => _app.githubRemoveToken();

  @override
  Future<List<String>> linkRepos(String section, List<String> repos) =>
      _app.githubLinkRepos(section: section, repos: repos);

  @override
  Future<List<String>> unlinkRepo(String section, String repo) =>
      _app.githubUnlinkRepo(section: section, repo: repo);

  @override
  Future<GitHubSettings> setAgentRepos(List<String> repos) =>
      _app.githubSetAgentRepos(repos: repos);

  @override
  Future<RepoChoices> availableRepos() => _app.githubAvailableRepos();

  @override
  Future<List<RepoLockState>> lockState(List<String> repos) => _app.githubLockState(repos: repos);

  @override
  Future<RepoLockState> unlock(String repo) => _app.githubUnlock(repo: repo);

  @override
  Future<RepoLockState> lock(String repo) => _app.githubLock(repo: repo);

  @override
  Future<RepoLockState> setAlwaysEditable(String repo, {required bool always}) =>
      _app.githubSetAlwaysEditable(repo: repo, always: always);

  @override
  Future<GitHubStatus> status() => _app.githubStatus();

  @override
  Future<GitHubStatus> refresh() => _app.githubRefresh();

  @override
  Future<List<IssueProject>> projects(List<String> repos) => _app.githubProjects(repos: repos);

  @override
  Future<List<IssueSummary>> issues(List<String> repos, String state, {String? label}) =>
      _app.githubIssues(repos: repos, state: state, label: label);

  @override
  Future<IssueBoard> board(List<String> repos, {String? project}) =>
      _app.githubBoard(repos: repos, project: project);

  @override
  Future<List<IssueLabel>> labels(String repo) => _app.githubLabels(repo: repo);

  @override
  Future<List<String>> assignees(String repo) => _app.githubAssignees(repo: repo);

  @override
  Future<IssueDetail> issue(String issue) => _app.githubIssue(issue: issue);

  @override
  Future<QueuedWrite> createIssue(String repo, String title, String body) =>
      _app.githubCreateIssue(repo: repo, title: title, body: body);

  @override
  Future<QueuedWrite> editIssue(String issue, IssueEdit edit, String baseUpdatedAt) =>
      _app.githubEditIssue(issue: issue, edit: edit, baseUpdatedAt: baseUpdatedAt);

  @override
  Future<QueuedWrite> comment(String issue, String body) =>
      _app.githubComment(issue: issue, body: body);

  @override
  Future<QueuedWrite> setStatus(String issue, String project, String? status) =>
      _app.githubSetStatus(issue: issue, project: project, status: status);

  @override
  Future<void> resolve(String opId, {required bool mine}) =>
      _app.githubResolve(opId: opId, mine: mine);

  @override
  Future<LinkedNote> issueNote(String issue) => _app.githubIssueNote(issue: issue);

  @override
  Future<List<PullSummary>> pulls(List<String> repos, String state) =>
      _app.githubPulls(repos: repos, state: state);

  @override
  Future<PullDetail> pull(String pull) => _app.githubPull(pull: pull);

  @override
  Future<QueuedWrite> commentOnPull(String pull, String body) =>
      _app.githubCommentOnPull(pull: pull, body: body);

  @override
  Future<List<BranchInfo>> branches(String repo) => _app.githubBranches(repo: repo);

  @override
  Future<List<RunInfo>> runs(List<String> repos) => _app.githubRuns(repos: repos);

  // Phase D: pull requests, runs and branches

  @override
  Future<PullLive> pullLive(String pull) => _app.githubPullLive(pull: pull);

  @override
  Future<String> createPull(
    String repo,
    String base,
    String head,
    String title,
    String body, {
    required bool draft,
  }) => _app.githubCreatePull(
    repo: repo,
    base: base,
    head: head,
    title: title,
    body: body,
    draft: draft,
  );

  @override
  Future<PullDetail> editPull(String pull, PullEdit edit) =>
      _app.githubEditPull(pull: pull, edit: edit);

  @override
  Future<PullDetail> mergePull(
    String pull,
    String method,
    String sha, {
    String? title,
    String? message,
    required bool deleteBranch,
  }) => _app.githubMergePull(
    pull: pull,
    method: method,
    sha: sha,
    title: title,
    message: message,
    deleteBranch: deleteBranch,
  );

  @override
  Future<List<PullCommit>> pullCommits(String pull) => _app.githubPullCommits(pull: pull);

  @override
  Future<List<RunInfo>> pullChecks(String pull) => _app.githubPullChecks(pull: pull);

  @override
  Future<List<JobInfo>> runJobs(String repo, int run) => _app.githubRunJobs(repo: repo, run: run);

  @override
  Future<JobLog> jobLog(String repo, int job) => _app.githubJobLog(repo: repo, job: job);

  @override
  Future<void> rerunRun(String repo, int run) => _app.githubRerunRun(repo: repo, run: run);

  @override
  Future<void> rerunFailedJobs(String repo, int run) =>
      _app.githubRerunFailedJobs(repo: repo, run: run);

  @override
  Future<void> cancelRun(String repo, int run) => _app.githubCancelRun(repo: repo, run: run);

  @override
  Future<BranchInfo> createBranch(String repo, String name, String from) =>
      _app.githubCreateBranch(repo: repo, name: name, from: from);

  @override
  Future<String> deleteBranch(String repo, String name) =>
      _app.githubDeleteBranch(repo: repo, name: name);

  // Phase D: diffs, reviews and code
  @override
  Future<List<DiffFile>> pullFiles(String pull) => _app.githubPullFiles(pull: pull);

  @override
  Future<List<LineComment>> lineComments(String pull) => _app.githubLineComments(pull: pull);

  @override
  Future<void> reviewPull(
    int signIn,
    String pull,
    String sha,
    String event,
    String body,
    List<NewLineComment> comments,
  ) => _app.githubReviewPull(
    signIn: signIn,
    pull: pull,
    sha: sha,
    event: event,
    body: body,
    comments: comments,
  );

  @override
  Future<KeptReview> reviewNotes(String pull) => _app.githubReviewNotes(pull: pull);

  @override
  Future<void> keepReviewNote(String account, String pull, ReviewNote note) =>
      _app.githubKeepReviewNote(account: account, pull: pull, note: note);

  @override
  Future<void> dropReviewNote(String account, String pull, String id) =>
      _app.githubDropReviewNote(account: account, pull: pull, id: id);

  @override
  Future<LineComment> lineComment(int signIn, String pull, String sha, NewLineComment comment) =>
      _app.githubLineComment(signIn: signIn, pull: pull, sha: sha, comment: comment);

  @override
  Future<LineComment> replyLineComment(int signIn, String pull, int id, String body) =>
      _app.githubReplyLineComment(signIn: signIn, pull: pull, id: id, body: body);

  @override
  Future<CommitPage> commits(String repo, String branch, int page) =>
      _app.githubCommits(repo: repo, branch: branch, page: page);

  @override
  Future<CommitDetail> commit(String repo, String sha) => _app.githubCommit(repo: repo, sha: sha);

  @override
  Future<CodeTree> tree(String repo, String branch, {String? path}) =>
      _app.githubTree(repo: repo, branch: branch, path: path);

  @override
  Future<FileContent> file(String repo, String branch, String path) =>
      _app.githubFile(repo: repo, branch: branch, path: path);

  @override
  Future<List<ReleaseInfo>> releases(String repo) => _app.githubReleases(repo: repo);

  @override
  Future<List<TagInfo>> tags(String repo) => _app.githubTags(repo: repo);
}

// `owner/repo#12` → `#12`, or "new" while GitHub hasn't numbered one made offline.
String issueNumber(String issue) {
  final number = issue.substring(issue.lastIndexOf('#') + 1);
  return number.startsWith('local-') ? 'new' : '#$number';
}

// `owner/repo#12` → `owner/repo`.
String issueRepo(String issue) => issue.substring(0, issue.lastIndexOf('#'));

// The words Settings and the Issues view show for a refresh's problem.
String? problemWords(GitHubProblem? problem) => switch (problem?.kind) {
  null => null,
  'noToken' => 'Add a GitHub token in Settings to bring in issues.',
  'badToken' => 'GitHub refused this token. It may have expired or been revoked. Replace it.',
  'missingScope' =>
    'GitHub refused access to ${problem!.repo ?? 'a repository'}. Check the name, and that '
        'the token has the repo and project scopes.',
  'offline' => 'GitHub can’t be reached. Showing the issues as last refreshed.',
  'rateLimited' => 'GitHub asked CortexMD to slow down. It will refresh again shortly.',
  _ => 'Refreshing from GitHub failed. ${problem!.message ?? ''}'.trim(),
};
