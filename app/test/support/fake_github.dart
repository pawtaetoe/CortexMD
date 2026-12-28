// In-memory GitHub Work tier, repository admin and people calls for widget tests: a
// mirrored repository with a few issues and a project board, an admin token, Peers and the
// server's people. Writes are kept in lists for tests to read.
import 'dart:async';

import 'package:cortexmd/src/core/github_calls.dart';
import 'package:cortexmd/src/core/people_calls.dart';
import 'package:cortexmd/src/core/repo_admin_calls.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/github.dart';
import 'package:cortexmd/src/rust/api/github_admin.dart';
import 'package:cortexmd/src/rust/api/github_code.dart';
import 'package:cortexmd/src/rust/api/github_live.dart';
import 'package:cortexmd/src/rust/api/github_pulls.dart';
import 'package:cortexmd/src/rust/api/people.dart';
import 'package:cortexmd/src/rust/api/settings.dart';

IssueSummary summaryOf(
  int number,
  String title, {
  String state = 'open',
  List<String> labels = const [],
  bool pending = false,
}) => IssueSummary(
  issue: 'octo/notes#$number',
  title: title,
  state: state,
  labels: labels,
  assignees: number.isEven ? const ['ada'] : const [],
  updatedAt: '2026-12-0${number % 9 + 1}T10:00:00Z',
  pending: pending,
);

class FakeGitHub implements GitHubCalls {
  FakeGitHub({required this.onNote});

  // Makes the page Issue to Note made, as app-core would.
  final void Function(String path, String title) onNote;
  var token = 'saved';
  // Local's links.
  var repos = ['octo/notes'];
  // Each space's links, by section (`space:<slug>`).
  final spaceRepos = <String, List<String>>{};
  var agentRepos = <String>[];
  final list = [
    summaryOf(12, 'Calendar week view drops all-day events', labels: ['bug']),
    summaryOf(11, 'Share dialog: copy link twice', labels: ['bug', 'ui']),
    summaryOf(10, 'Notion import resumes after a crash', labels: ['import']),
    summaryOf(9, 'Ship the Issues board', labels: ['ui']),
    summaryOf(8, 'Peers picker shows GitHub logins'),
    summaryOf(7, 'Old sync bug', state: 'closed', labels: ['bug']),
  ];
  final created = <(String, String, String)>[];
  final edits = <(String, IssueEdit)>[];
  final comments = <(String, String)>[];
  final resolved = <(String, bool)>[];
  final statusMoves = <(String, String?)>[];
  var changes = <QueuedChange>[];
  GitHubProblem? problem;
  var refreshes = 0;

  // The mirror set: Local's links, then the spaces', each once.
  List<String> get _mirrored =>
      {...repos, for (final linked in spaceRepos.values) ...linked}.toList();

  GitHubSettings get _settings =>
      GitHubSettings(token: token, repos: _mirrored, localRepos: repos, agentRepos: agentRepos);

  @override
  Future<GitHubSettings> settings() async {
    if (settingsFailure case final failure?) throw failure;
    return _settings;
  }

  // Set to refuse reading the settings.
  BridgeError? settingsFailure;

  @override
  Future<GitHubSettings> setToken(String token) async {
    if (!token.startsWith('ghp_') && !token.startsWith('github_pat_')) {
      throw const BridgeError(
        code: 'PATH_INVALID',
        message: 'That doesn’t look like a GitHub token. Paste a token that starts with ghp_ or github_pat_.',
      );
    }
    this.token = 'saved';
    return _settings;
  }

  @override
  Future<GitHubSettings> removeToken() async {
    if (removeFailure case final failure?) throw failure;
    token = 'none';
    return _settings;
  }

  // Set to refuse forgetting the token, as a locked credential store does.
  BridgeError? removeFailure;

  // Refuses the next link with these words, as the server does at its cap or on an archived space.
  String? linkFailure;
  // Every link and unlink asked for, as (section, repo, linked).
  final linkCalls = <(String, String, bool)>[];

  @override
  Future<List<String>> linkRepos(String section, List<String> repos) async {
    await changeGate?.future;
    final failure = linkFailure;
    if (failure != null) {
      linkFailure = null;
      throw BridgeError(code: 'POLICY_DENIED', message: failure);
    }
    linkCalls.addAll([for (final repo in repos) (section, repo, true)]);
    final linked = _linksOf(section);
    return _setLinks(section, [
      ...linked,
      for (final repo in repos)
        if (!linked.contains(repo)) repo,
    ]);
  }

  @override
  Future<List<String>> unlinkRepo(String section, String repo) async {
    linkCalls.add((section, repo, false));
    return _setLinks(section, [
      for (final each in _linksOf(section))
        if (each != repo) each,
    ]);
  }

  // `local` or `space:<slug>`, as app-core takes them.
  List<String> _linksOf(String section) {
    if (section == 'local') return repos;
    if (section.startsWith('space:') && section.length > 'space:'.length) {
      return spaceRepos[section] ?? const [];
    }
    throw const BridgeError(code: 'PATH_INVALID', message: 'That isn’t a sidebar section.');
  }

  List<String> _setLinks(String section, List<String> linked) {
    if (section == 'local') {
      repos = linked;
    } else {
      spaceRepos[section] = linked;
    }
    return linked;
  }

  @override
  Future<GitHubSettings> setAgentRepos(List<String> repos) async {
    agentRepos = repos;
    return _settings;
  }

  @override
  Future<RepoChoices> availableRepos() async => const RepoChoices(
    repos: [
      RepoChoice(name: 'octo/notes', private: true, description: 'Notes app'),
      RepoChoice(name: 'octo/site', private: false),
    ],
    more: false,
  );

  // Repositories that start read-only, as one not the token user's does; the rest start
  // editable as owned. An unlock lasts 30 minutes from when it was asked for.
  final readOnly = <String>{};
  final alwaysEditable = <String>{};
  final unlocked = <String>{};
  var unlockedUntil = 0;
  // Lock calls in words, in order: `unlock o/r`, `lock o/r`, `always o/r on`.
  final lockCalls = <String>[];

  RepoLockState lockOf(String repo) {
    final reason = alwaysEditable.contains(repo)
        ? 'alwaysEditable'
        : !readOnly.contains(repo)
        ? 'owned'
        : unlocked.contains(repo)
        ? 'unlocked'
        : 'locked';
    return RepoLockState(
      repo: repo,
      editable: reason != 'locked',
      reason: reason,
      unlockedUntil: reason == 'unlocked' ? unlockedUntil : null,
    );
  }

  @override
  Future<List<RepoLockState>> lockState(List<String> repos) async => [
    for (final repo in {..._mirrored, ...repos}) lockOf(repo),
  ];

  // Refuses to unlock a repository or make it always editable with these words, while set.
  String? lockFailure;

  void _refuseLock() {
    if (lockFailure case final failure?) {
      throw BridgeError(code: 'SERVER_OFFLINE', message: failure);
    }
  }

  @override
  Future<RepoLockState> unlock(String repo) async {
    _refuseLock();
    lockCalls.add('unlock $repo');
    unlocked.add(repo);
    unlockedUntil = DateTime.now().millisecondsSinceEpoch ~/ 1000 + 1800;
    return lockOf(repo);
  }

  @override
  Future<RepoLockState> lock(String repo) async {
    lockCalls.add('lock $repo');
    unlocked.remove(repo);
    return lockOf(repo);
  }

  @override
  Future<RepoLockState> setAlwaysEditable(String repo, {required bool always}) async {
    _refuseLock();
    lockCalls.add('always $repo ${always ? 'on' : 'off'}');
    if (always) {
      alwaysEditable.add(repo);
    } else {
      alwaysEditable.remove(repo);
      readOnly.add(repo);
      unlocked.remove(repo);
    }
    return lockOf(repo);
  }

  GitHubStatus get _status => GitHubStatus(
    refreshing: false,
    lastRefreshed: 1765180800,
    problem: problem,
    statusMoves: true,
  );

  @override
  Future<GitHubStatus> status() async => _status;

  @override
  Future<GitHubStatus> refresh() async {
    refreshes++;
    return _status;
  }

  // Whether the project's Status can be changed from here.
  var projectCanUpdate = true;

  // More projects than Roadmap, for the Board's picker.
  final extraProjects = <IssueProject>[];

  // The repositories each read was asked for, newest last, and the Board's project asked for.
  final reads = <List<String>>[];
  final boardProjects = <String?>[];

  @override
  Future<List<IssueProject>> projects(List<String> repos) async => [
    IssueProject(
      id: 'P1',
      title: 'Roadmap',
      canUpdate: projectCanUpdate,
      statusOptions: const ['Todo', 'In progress', 'Done'],
    ),
    ...extraProjects,
  ];

  @override
  Future<List<IssueSummary>> issues(List<String> repos, String state, {String? label}) async {
    reads.add(repos);
    return [
      for (final each in list)
        if ((state == 'all' || each.state == state) &&
            (label == null || each.labels.contains(label)))
          each,
    ];
  }

  @override
  Future<IssueBoard> board(List<String> repos, {String? project}) async {
    reads.add(repos);
    boardProjects.add(project);
    final open = list.where((each) => each.state == 'open').toList();
    return IssueBoard(
      columns: [
        IssueColumn(name: 'Todo', issues: open.sublist(0, 2)),
        IssueColumn(name: 'In progress', issues: open.sublist(2, 4)),
        IssueColumn(name: 'Done', issues: open.sublist(4)),
      ],
    );
  }

  // What the pickers offer: the repository's labels, and logins seen as assignees on it.
  var repoLabels = const [
    IssueLabel(name: 'bug', color: 'd73a4a'),
    IssueLabel(name: 'import', color: 'a2eeef'),
    IssueLabel(name: 'ui', color: '0075ca'),
  ];
  var seenAssignees = const ['ada', 'alan'];
  // Holds both picker reads until it completes, to look at a picker while it loads.
  Completer<void>? pickerGate;

  @override
  Future<List<IssueLabel>> labels(String repo) async {
    await pickerGate?.future;
    return repoLabels;
  }

  @override
  Future<List<String>> assignees(String repo) async {
    await pickerGate?.future;
    return seenAssignees;
  }

  // Holds every issue read until it completes, to look at the pane while it reads.
  Future<void>? holdIssue;

  @override
  Future<IssueDetail> issue(String issue) async {
    await holdIssue;
    final summary = list.firstWhere((each) => each.issue == issue);
    return IssueDetail(
      summary: summary,
      body: 'Steps to see it:\n\n1. Open the calendar.\n2. Switch to Week.',
      author: 'grace',
      createdAt: '2026-12-01T09:00:00Z',
      statuses: const [IssueStatusIn(projectId: 'P1', project: 'Roadmap', status: 'Todo')],
      subIssues: const [],
      comments: const [
        IssueComment(
          id: 'c1',
          author: 'ada',
          body: 'Seen on Linux too.',
          createdAt: '2026-12-02T09:00:00Z',
          pending: false,
        ),
      ],
      changes: changes,
    );
  }

  @override
  Future<QueuedWrite> createIssue(String repo, String title, String body) async {
    await createGate?.future;
    created.add((repo, title, body));
    final target = '$repo#local-${created.length}';
    list.insert(
      0,
      IssueSummary(
        issue: target,
        title: title,
        state: 'open',
        labels: const [],
        assignees: const [],
        updatedAt: '2026-12-08T10:00:00Z',
        pending: true,
      ),
    );
    return QueuedWrite(opId: 'op-${created.length}', status: 'pending', target: target);
  }

  @override
  Future<QueuedWrite> editIssue(String issue, IssueEdit edit, String baseUpdatedAt) async {
    edits.add((issue, edit));
    return QueuedWrite(opId: 'op-edit', status: 'pending', target: issue);
  }

  @override
  Future<QueuedWrite> comment(String issue, String body) async {
    comments.add((issue, body));
    return QueuedWrite(opId: 'op-comment', status: 'pending', target: issue);
  }

  // Refuses the next Status move with these words.
  String? failStatus;

  @override
  Future<QueuedWrite> setStatus(String issue, String project, String? status) async {
    final failure = failStatus;
    if (failure != null) {
      failStatus = null;
      throw BridgeError(code: 'POLICY_DENIED', message: failure);
    }
    statusMoves.add((issue, status));
    return QueuedWrite(opId: 'op-status', status: 'pending', target: issue);
  }

  @override
  Future<void> resolve(String opId, {required bool mine}) async {
    resolved.add((opId, mine));
    changes = [
      for (final change in changes)
        if (change.opId != opId) change,
    ];
  }

  @override
  Future<LinkedNote> issueNote(String issue) async {
    final title = list.firstWhere((each) => each.issue == issue).title;
    final path = '$title.md';
    onNote(path, title);
    return LinkedNote(path: path, title: title);
  }

  // Pull requests of octo/notes: open (approved, checks passing), a draft, a merged one and a
  // closed one.
  var pullList = [
    pullOf(21, 'Week view keeps all-day events', head: 'feature/week', review: 'approved'),
    pullOf(
      20,
      'Share dialog copies once',
      head: 'fix/share',
      checks: 'failure',
      review: 'review_required',
    ),
    pullOf(19, 'Draft: import resume', head: 'feature/import', draft: true, checks: 'pending'),
    pullOf(18, 'Peers show GitHub logins', state: 'merged', head: 'feature/peers'),
    pullOf(17, 'Try a new board layout', state: 'closed', head: 'try/board'),
  ];
  // The repositories and state each pull request read was asked for, newest last.
  final pullReads = <(List<String>, String)>[];
  final pullComments = <(String, String)>[];
  // Holds every pull request read until it completes, to look at the pane while it reads.
  Future<void>? holdPull;

  @override
  Future<List<PullSummary>> pulls(List<String> repos, String state) async {
    pullReads.add((repos, state));
    return [
      for (final each in pullList)
        if ((state == 'all' || each.state == state) && repos.contains(issueRepo(each.pull))) each,
    ];
  }

  @override
  Future<PullDetail> pull(String pull) async {
    await holdPull;
    final summary = pullList.firstWhere((each) => each.pull == pull);
    return PullDetail(
      summary: summary,
      body: editedBody ?? 'Keeps all-day events in the week view.\n\nTested on Linux.',
      createdAt: '2026-12-01T09:00:00Z',
      comments: [
        const IssueComment(
          id: 'pc1',
          author: 'ada',
          body: 'Looks good to me.',
          createdAt: '2026-12-02T09:00:00Z',
          pending: false,
        ),
        for (final (target, body) in pullComments)
          if (target == pull)
            IssueComment(id: 'queued', author: 'me', body: body, createdAt: '', pending: true),
      ],
      changes: const [],
    );
  }

  @override
  Future<QueuedWrite> commentOnPull(String pull, String body) async {
    pullComments.add((pull, body));
    pullList = [
      for (final each in pullList)
        each.pull != pull
            ? each
            : PullSummary(
                pull: each.pull,
                title: each.title,
                state: each.state,
                draft: each.draft,
                author: each.author,
                head: each.head,
                base: each.base,
                review: each.review,
                checks: each.checks,
                updatedAt: each.updatedAt,
                pending: true,
              ),
    ];
    return QueuedWrite(opId: 'op-pull-comment', status: 'pending', target: pull);
  }

  // Branches of whichever repository is asked for: the default, two with a pull request
  // behind them, and one with no counts.
  var branchList = const [
    BranchInfo(
      repo: 'octo/notes',
      name: 'main',
      sha: 'aaaaaaa1111',
      committedAt: '2026-12-13T09:00:00Z',
      protected: true,
      isDefault: true,
    ),
    BranchInfo(
      repo: 'octo/notes',
      name: 'feature/week',
      sha: 'bbbbbbb2222',
      committedAt: '2026-12-12T09:00:00Z',
      protected: false,
      isDefault: false,
      ahead: 3,
      behind: 1,
    ),
    BranchInfo(
      repo: 'octo/notes',
      name: 'stale/old',
      sha: 'ccccccc3333',
      committedAt: '2026-10-01T09:00:00Z',
      protected: false,
      isDefault: false,
    ),
  ];
  // The repositories each branch read was asked for.
  final branchReads = <String>[];
  // Words that fail the next branch read, as when GitHub can't be reached.
  BridgeError? branchFailure;

  @override
  Future<List<BranchInfo>> branches(String repo) async {
    branchReads.add(repo);
    _live();
    final failure = branchFailure;
    if (failure != null) throw failure;
    return branchList;
  }

  // Runs across the section's repositories, newest first.
  var runList = const [
    RunInfo(
      repo: 'octo/notes',
      id: 301,
      workflow: 'CI',
      branch: 'main',
      status: 'completed',
      conclusion: 'failure',
      createdAt: '2026-12-13T10:00:00Z',
      durationSecs: 125,
      url: 'https://github.com/octo/notes/actions/runs/301',
    ),
    RunInfo(
      repo: 'octo/notes',
      id: 300,
      workflow: 'Release',
      branch: 'feature/week',
      status: 'in_progress',
      createdAt: '2026-12-13T09:00:00Z',
      url: 'https://github.com/octo/notes/actions/runs/300',
    ),
    RunInfo(
      repo: 'octo/notes',
      id: 299,
      workflow: 'CI',
      branch: 'main',
      status: 'completed',
      conclusion: 'success',
      createdAt: '2026-12-12T09:00:00Z',
      durationSecs: 3725,
      url: 'https://github.com/octo/notes/actions/runs/299',
    ),
  ];
  final runReads = <List<String>>[];

  @override
  Future<List<RunInfo>> runs(List<String> repos) async {
    runReads.add(repos);
    return [
      for (final each in runList)
        if (repos.contains(each.repo)) each,
    ];
  }

  // Phase D: pull requests, runs and branches

  // Set to make every live read and write below fail as when GitHub can't be reached.
  var liveOffline = false;
  // Refuses the next write of that name (createPull, editPull, mergePull, createBranch,
  // deleteBranch, rerunRun, rerunFailedJobs, cancelRun, reviewPull, lineComment or
  // replyLineComment), as a 403 or a 409 does.
  final writeFailures = <String, BridgeError>{};

  void _live() {
    if (liveOffline) {
      throw const BridgeError(code: 'SERVER_OFFLINE', message: 'GitHub can’t be reached.');
    }
  }

  // Refuses reading what GitHub says about a pull request, while set.
  BridgeError? liveRefusal;
  // Set to hold createIssue, createPull and createBranch back until it completes.
  Completer<void>? createGate;
  // Set to hold editPull, reviewPull and linkRepos back until it completes.
  Completer<void>? changeGate;

  void _write(String name) {
    _live();
    final failure = writeFailures.remove(name);
    if (failure != null) throw failure;
  }

  // What the Merge box reads, by pull request; this one when a pull request has none set.
  final liveOf = <String, PullLive>{};
  var defaultLive = const PullLive(
    headSha: 'f00dfeed1234',
    headRepo: 'octo/notes',
    mergeable: true,
    mergeableState: 'clean',
    mergeMethods: ['merge', 'squash', 'rebase'],
    canDeleteBranch: true,
    mergeTitle: 'Merge pull request #21 from octo/feature/week',
    mergeMessage: 'Week view keeps all-day events',
    squashTitle: 'Week view keeps all-day events (#21)',
    squashMessage: '* Keep all-day events\n* Fix the week header',
  );
  final liveReads = <String>[];

  // A push: the newest commit is `sha` now.
  void moveHead(String sha) {
    final was = defaultLive;
    defaultLive = PullLive(
      headSha: sha,
      headRepo: was.headRepo,
      mergeable: was.mergeable,
      mergeableState: was.mergeableState,
      mergeMethods: was.mergeMethods,
      canDeleteBranch: was.canDeleteBranch,
      mergeTitle: was.mergeTitle,
      mergeMessage: was.mergeMessage,
      squashTitle: was.squashTitle,
      squashMessage: was.squashMessage,
    );
  }

  @override
  Future<PullLive> pullLive(String pull) async {
    _live();
    liveReads.add(pull);
    if (liveRefusal case final refusal?) throw refusal;
    return liveOf[pull] ?? defaultLive;
  }

  final createdPulls =
      <({String repo, String base, String head, String title, String body, bool draft})>[];

  @override
  Future<String> createPull(
    String repo,
    String base,
    String head,
    String title,
    String body, {
    required bool draft,
  }) async {
    await createGate?.future;
    _write('createPull');
    createdPulls.add((repo: repo, base: base, head: head, title: title, body: body, draft: draft));
    final number = 30 + createdPulls.length;
    pullList = [
      pullOf(number, title, repo: repo, head: head, draft: draft, checks: null),
      ...pullList,
    ];
    return '$repo#$number';
  }

  final pullEdits = <(String, PullEdit)>[];

  @override
  Future<PullDetail> editPull(String pull, PullEdit edit) async {
    await changeGate?.future;
    _write('editPull');
    pullEdits.add((pull, edit));
    final was = pullList.firstWhere((each) => each.pull == pull);
    final next = PullSummary(
      pull: was.pull,
      title: edit.title ?? was.title,
      state: edit.state ?? was.state,
      draft: was.draft,
      author: was.author,
      head: was.head,
      base: edit.base ?? was.base,
      review: was.review,
      checks: was.checks,
      updatedAt: was.updatedAt,
      pending: false,
    );
    _replace(next);
    editedBody = edit.body ?? editedBody;
    return _detailOf(next);
  }

  // The description once edited; null while the original stands.
  String? editedBody;

  final merges =
      <
        ({
          String pull,
          String method,
          String sha,
          String? title,
          String? message,
          bool deleteBranch,
        })
      >[];

  @override
  Future<PullDetail> mergePull(
    String pull,
    String method,
    String sha, {
    String? title,
    String? message,
    required bool deleteBranch,
  }) async {
    _write('mergePull');
    merges.add((
      pull: pull,
      method: method,
      sha: sha,
      title: title,
      message: message,
      deleteBranch: deleteBranch,
    ));
    final was = pullList.firstWhere((each) => each.pull == pull);
    final next = PullSummary(
      pull: was.pull,
      title: was.title,
      state: 'merged',
      draft: was.draft,
      author: was.author,
      head: was.head,
      base: was.base,
      review: was.review,
      checks: was.checks,
      updatedAt: was.updatedAt,
      pending: false,
    );
    _replace(next);
    if (deleteBranch) {
      branchList = [
        for (final each in branchList)
          if (each.name != was.head) each,
      ];
    }
    return _detailOf(next);
  }

  void _replace(PullSummary next) =>
      pullList = [for (final each in pullList) each.pull == next.pull ? next : each];

  PullDetail _detailOf(PullSummary summary) => PullDetail(
    summary: summary,
    body: editedBody ?? 'Keeps all-day events in the week view.\n\nTested on Linux.',
    createdAt: '2026-12-01T09:00:00Z',
    comments: const [],
    changes: const [],
  );

  var pullCommitList = const [
    PullCommit(
      sha: 'abcdef1234567',
      title: 'Keep all-day events',
      author: 'grace',
      authoredAt: '2026-12-01T09:00:00Z',
    ),
    PullCommit(
      sha: '1234567abcdef',
      title: 'Fix the week header',
      author: 'ada',
      authoredAt: '2026-12-01T11:00:00Z',
    ),
  ];

  @override
  Future<List<PullCommit>> pullCommits(String pull) async {
    _live();
    return pullCommitList;
  }

  @override
  Future<List<RunInfo>> pullChecks(String pull) async {
    _live();
    return runList.where((each) => each.branch == 'main' || each.branch == 'feature/week').toList();
  }

  // The jobs of each run by id, and each job's log by id.
  final jobsOf = <int, List<JobInfo>>{};
  final logOf = <int, JobLog>{};
  final jobReads = <int>[];
  final logReads = <int>[];

  @override
  Future<List<JobInfo>> runJobs(String repo, int run) async {
    _live();
    jobReads.add(run);
    return jobsOf[run] ?? const [];
  }

  @override
  Future<JobLog> jobLog(String repo, int job) async {
    _live();
    logReads.add(job);
    final log = logOf[job];
    if (log == null) throw const BridgeError(code: 'NOT_FOUND', message: 'No log yet.');
    return log;
  }

  // Run actions asked for, in words: `rerun 301`, `rerun failed 301`, `cancel 301`.
  final runActions = <String>[];

  @override
  Future<void> rerunRun(String repo, int run) async {
    _write('rerunRun');
    runActions.add('rerun $run');
  }

  @override
  Future<void> rerunFailedJobs(String repo, int run) async {
    _write('rerunFailedJobs');
    runActions.add('rerun failed $run');
  }

  @override
  Future<void> cancelRun(String repo, int run) async {
    _write('cancelRun');
    runActions.add('cancel $run');
  }

  final createdBranches = <(String, String)>[];
  final deletedBranches = <String>[];

  @override
  Future<BranchInfo> createBranch(String repo, String name, String from) async {
    await createGate?.future;
    _write('createBranch');
    createdBranches.add((name, from));
    // A branch made from a branch points at its sha; from a sha, at that sha.
    final source = branchList.where((each) => each.name == from).firstOrNull;
    final made = BranchInfo(
      repo: repo,
      name: name,
      sha: source?.sha ?? from,
      committedAt: '2026-12-14T09:00:00Z',
      protected: false,
      isDefault: false,
    );
    branchList = [...branchList, made];
    return made;
  }

  @override
  Future<String> deleteBranch(String repo, String name) async {
    _write('deleteBranch');
    final gone = branchList.firstWhere((each) => each.name == name);
    if (gone.isDefault || gone.protected) {
      throw const BridgeError(
        code: 'POLICY_DENIED',
        message: 'The default and protected branches can’t be deleted.',
      );
    }
    deletedBranches.add(name);
    branchList = [
      for (final each in branchList)
        if (each.name != name) each,
    ];
    return gone.sha;
  }

  // Phase D: diffs, reviews and code (offline and refusals as in the block above)

  // The files every pull request changes, and the line comments already on it.
  var pullFileList = <DiffFile>[
    diffFileOf('lib/week.dart', [
      (kind: 'context', old: 10, new_: 10, text: 'final days = 7;'),
      (kind: 'del', old: 11, new_: null, text: 'final all = false;'),
      (kind: 'add', old: null, new_: 11, text: 'final all = true;'),
      (kind: 'add', old: null, new_: 12, text: 'final grid = days * 24;'),
      (kind: 'context', old: 12, new_: 13, text: 'return days;'),
      (kind: 'note', old: null, new_: null, text: 'No newline at end of file'),
    ]),
    const DiffFile(
      path: 'assets/logo.png',
      status: 'modified',
      additions: 0,
      deletions: 0,
      binary: true,
      tooLarge: false,
      lineCount: 0,
      hunks: [],
      url: 'https://github.com/octo/notes/pull/12/files#diff-logo',
    ),
    const DiffFile(
      path: 'lib/generated.dart',
      status: 'modified',
      additions: 4000,
      deletions: 1200,
      binary: false,
      tooLarge: true,
      lineCount: 0,
      hunks: [],
      url: 'https://github.com/octo/notes/pull/12/files#diff-generated',
    ),
  ];
  var lineCommentList = <LineComment>[];
  final pullFileReads = <String>[];
  // Every review sent, as (pull, event, body, comments).
  final reviews = <(String, String, String, List<NewLineComment>)>[];
  // Every single comment sent, as (pull, sha, comment).
  final singleComments = <(String, String, NewLineComment)>[];
  final replies = <(String, int, String)>[];

  LineComment _made(NewLineComment comment, {int? replyTo}) => LineComment(
    id: 900 + lineCommentList.length,
    path: comment.path,
    line: comment.line,
    side: comment.side,
    startLine: comment.startLine,
    inReplyTo: replyTo,
    author: 'me',
    body: comment.body,
    createdAt: '2026-12-14T09:00:00Z',
    outdated: false,
  );

  @override
  Future<List<DiffFile>> pullFiles(String pull) async {
    _live();
    await filesGate?.future;
    pullFileReads.add(pull);
    final read = pullFileList;
    duringFileRead?.call();
    return read;
  }

  // Set to hold reading files back until it completes.
  Completer<void>? filesGate;
  // Runs as the files are read, such as a push.
  void Function()? duringFileRead;

  @override
  Future<List<LineComment>> lineComments(String pull) async {
    _live();
    if (commentsFailure case final failure?) throw failure;
    return lineCommentList;
  }

  @override
  Future<void> reviewPull(
    int signIn,
    String pull,
    String sha,
    String event,
    String body,
    List<NewLineComment> comments,
  ) async {
    _written(signIn);
    await changeGate?.future;
    _write('reviewPull');
    reviews.add((pull, event, body, comments));
    reviewShas.add(sha);
    lineCommentList = [...lineCommentList, for (final comment in comments) _made(comment)];
  }

  // Set to refuse reading line comments.
  BridgeError? commentsFailure;
  // The head each review was made on.
  final reviewShas = <String>[];
  // The device's kept review notes, by account and pull request, then id; share it between two
  // fakes for two windows, or for the app started again.
  var kept = <(String, String), Map<String, ReviewNote>>{};
  String? account = 'ada';
  // The token in use, by number.
  var signIn = 1;

  // Another token took the place of the last; GitHub says it is `login`'s, or nothing.
  void changeToken(String? login) {
    signIn += 1;
    account = login;
  }

  // Refuses what was written under another token, as Rust does.
  void _written(int under) {
    if (under == signIn) return;
    throw const BridgeError(code: 'POLICY_DENIED', message: 'The GitHub token was just changed.');
  }

  // Set to refuse keeping notes, as on a full disk.
  var keepFails = false;
  // Set to hold keeping notes back until it completes.
  Completer<void>? keepGate;

  // Set to refuse reading notes.
  var notesFail = false;
  // Set to hold the next answer, as it was when asked for, until it completes.
  Completer<void>? notesGate;

  @override
  Future<KeptReview> reviewNotes(String pull) async {
    if (notesFail) throw const BridgeError(code: 'INTERNAL', message: 'The disk can’t be read.');
    final answer = KeptReview(
      account: account,
      signIn: signIn,
      notes: [...?kept[(account ?? '', pull)]?.values],
    );
    final gate = notesGate;
    notesGate = null;
    await gate?.future;
    return answer;
  }

  @override
  Future<void> keepReviewNote(String account, String pull, ReviewNote note) async {
    await keepGate?.future;
    if (keepFails || account != this.account) {
      throw const BridgeError(code: 'INTERNAL', message: 'The disk is full.');
    }
    (kept[(account, pull)] ??= {})[note.id] = note;
  }

  @override
  Future<void> dropReviewNote(String account, String pull, String id) async =>
      kept[(account, pull)]?.remove(id);

  @override
  Future<LineComment> lineComment(
    int signIn,
    String pull,
    String sha,
    NewLineComment comment,
  ) async {
    _written(signIn);
    _write('lineComment');
    singleComments.add((pull, sha, comment));
    final made = _made(comment);
    lineCommentList = [...lineCommentList, made];
    return made;
  }

  @override
  Future<LineComment> replyLineComment(int signIn, String pull, int id, String body) async {
    _written(signIn);
    _write('replyLineComment');
    replies.add((pull, id, body));
    final root = lineCommentList.firstWhere((each) => each.id == id);
    final made = _made(
      NewLineComment(path: root.path, line: root.line ?? 0, side: root.side, body: body),
      replyTo: id,
    );
    lineCommentList = [...lineCommentList, made];
    return made;
  }

  // The branch's commits, newest first; 45 so there are two pages.
  var commitList = [
    for (var at = 45; at > 0; at--)
      CommitInfo(
        sha: 'c0ffee${at.toString().padLeft(2, '0')}aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
        title: 'Commit number $at',
        message: 'Commit number $at\n\nWhy it changed.',
        author: 'grace',
        authoredAt: '2026-12-13T09:00:00Z',
        url: 'https://github.com/octo/notes/commit/c0ffee$at',
      ),
  ];
  // The files every commit changes.
  var commitFiles = <DiffFile>[];
  // The (branch, page) of every commits read.
  final commitReads = <(String, int)>[];
  final commitDetailReads = <String>[];

  @override
  Future<CommitPage> commits(String repo, String branch, int page) async {
    _live();
    commitReads.add((branch, page));
    final from = (page - 1) * 30;
    final to = from + 30;
    return CommitPage(
      commits: commitList.skip(from).take(30).toList(),
      more: commitList.length > to,
    );
  }

  @override
  Future<CommitDetail> commit(String repo, String sha) async {
    _live();
    commitDetailReads.add(sha);
    final info = commitList.firstWhere((each) => each.sha == sha);
    return CommitDetail(
      info: info,
      parents: const ['b0b0b0b0'],
      additions: 2,
      deletions: 1,
      files: commitFiles.isEmpty ? pullFileList : commitFiles,
    );
  }

  // The repository's whole tree, parents before children as GitHub lists it.
  var treeList = const [
    TreeEntry(path: 'README.md', kind: 'file', size: 120),
    TreeEntry(path: 'docs', kind: 'dir'),
    TreeEntry(path: 'docs/guide.md', kind: 'file', size: 300),
    TreeEntry(path: 'src', kind: 'dir'),
    TreeEntry(path: 'src/main.rs', kind: 'file', size: 800),
    TreeEntry(path: 'src/logo.png', kind: 'file', size: 4000),
  ];
  // Whether the whole tree comes back cut short, with only the root's children.
  var treeTruncated = false;
  // The (branch, path) of every tree read.
  final treeReads = <(String, String?)>[];
  // File answers by path; a path with none is a short text file.
  final fileAnswers = <String, FileContent>{};
  final fileReads = <(String, String)>[];

  @override
  Future<CodeTree> tree(String repo, String branch, {String? path}) async {
    _live();
    treeReads.add((branch, path));
    final all = path == null && !treeTruncated;
    final prefix = path == null ? '' : '$path/';
    return CodeTree(
      sha: 'tree-$branch',
      truncated: path == null && treeTruncated,
      entries: [
        for (final entry in treeList)
          if (all ||
              (entry.path.startsWith(prefix) && !entry.path.substring(prefix.length).contains('/')))
            entry,
      ],
    );
  }

  @override
  Future<FileContent> file(String repo, String branch, String path) async {
    _live();
    fileReads.add((branch, path));
    return fileAnswers[path] ??
        FileContent(
          path: path,
          size: 20,
          kind: 'text',
          text: 'first line\nsecond line',
          url: 'https://github.com/$repo/blob/$branch/$path',
        );
  }

  var releaseList = const [
    ReleaseInfo(
      name: 'Notes 0.3.1',
      tag: 'v0.3.1',
      publishedAt: '2026-12-10T09:00:00Z',
      draft: false,
      prerelease: false,
      notes: 'Fixes **the** Notion import.',
      url: 'https://github.com/octo/notes/releases/tag/v0.3.1',
      assets: [
        ReleaseAsset(
          name: 'notes-linux.AppImage',
          size: 52428800,
          url: 'https://github.com/octo/notes/releases/download/v0.3.1/notes-linux.AppImage',
        ),
      ],
    ),
    ReleaseInfo(
      name: 'v0.4.0-rc1',
      tag: 'v0.4.0-rc1',
      draft: true,
      prerelease: true,
      notes: '',
      url: 'https://github.com/octo/notes/releases/tag/v0.4.0-rc1',
      assets: [],
    ),
  ];
  var tagList = const [
    TagInfo(name: 'v0.3.1', sha: 'abcdef1234567', date: '2026-12-10T09:00:00Z'),
    TagInfo(name: 'v0.3.0', sha: '1234567abcdef'),
  ];

  @override
  Future<List<ReleaseInfo>> releases(String repo) async {
    _live();
    return releaseList;
  }

  @override
  Future<List<TagInfo>> tags(String repo) async {
    _live();
    return tagList;
  }
}

typedef DiffLineSpec = ({String kind, int? old, int? new_, String text});

// A modified file with one hunk of `lines`.
DiffFile diffFileOf(String path, List<DiffLineSpec> lines, {String status = 'modified'}) =>
    DiffFile(
      path: path,
      status: status,
      additions: lines.where((line) => line.kind == 'add').length,
      deletions: lines.where((line) => line.kind == 'del').length,
      binary: false,
      tooLarge: false,
      lineCount: lines.length,
      hunks: [
        DiffHunk(
          header: '@@ -10,3 +10,4 @@ class Week',
          lines: [
            for (final line in lines)
              CodeDiffLine(kind: line.kind, old: line.old, new_: line.new_, text: line.text),
          ],
        ),
      ],
      url: 'https://github.com/octo/notes/pull/12/files#diff-$path',
    );

// A file of `count` rows: three in five are context, then an add and a del alternating.
DiffFile bigDiffFile(String path, int count) => diffFileOf(path, [
  for (var at = 0; at < count; at++)
    switch (at % 5) {
      3 => (kind: 'add', old: null, new_: at + 1, text: 'added line $at'),
      4 => (kind: 'del', old: at + 1, new_: null, text: 'removed line $at'),
      _ => (kind: 'context', old: at + 1, new_: at + 1, text: 'context line $at'),
    },
]);

PullSummary pullOf(
  int number,
  String title, {
  String repo = 'octo/notes',
  String state = 'open',
  String head = 'feature/x',
  bool draft = false,
  String? review,
  String? checks = 'success',
  bool pending = false,
}) => PullSummary(
  pull: '$repo#$number',
  title: title,
  state: state,
  draft: draft,
  author: 'grace',
  head: head,
  base: 'main',
  review: review,
  checks: checks,
  updatedAt: '2026-12-1${number % 5}T10:00:00Z',
  pending: pending,
);

class FakeRepoAdmin implements RepoAdminCalls {
  var token = 'saved';
  var locked = false;
  // Calls that changed something, in words, in order.
  final calls = <String>[];
  final secretNames = [
    const SecretName(name: 'DEPLOY_KEY', updatedAt: '2026-11-30T12:00:00Z'),
    const SecretName(name: 'NPM_TOKEN', updatedAt: '2026-10-02T08:00:00Z'),
  ];
  final people = [
    const RepoCollaborator(login: 'ada', role: 'admin'),
    const RepoCollaborator(login: 'grace', role: 'write'),
  ];
  var settingsView = const RepoSettingsView(
    description: 'Notes app',
    topics: ['notes', 'markdown'],
    visibility: 'private',
    defaultBranch: 'main',
    branches: ['main', 'dev'],
    hasIssues: true,
    hasWiki: false,
    hasProjects: true,
    hasDiscussions: false,
    allowMergeCommit: false,
    allowSquashMerge: true,
    allowRebaseMerge: true,
    deleteBranchOnMerge: true,
    archived: false,
  );

  AdminSettings get _settings =>
      AdminSettings(token: token, login: token == 'none' ? null : 'ada', locked: locked);

  @override
  Future<AdminSettings> settings() async => _settings;

  // Refuses an admin token with these words, while set.
  String? tokenFailure;

  @override
  Future<AdminSettings> setToken(String token) async {
    if (tokenFailure case final failure?) {
      throw BridgeError(code: 'SERVER_OFFLINE', message: failure);
    }
    this.token = 'saved';
    return _settings;
  }

  @override
  Future<AdminSettings> removeToken() async {
    token = 'none';
    return _settings;
  }

  @override
  Future<AdminUnlock> unlock({required bool present}) async {
    if (!present) throw const BridgeError(code: 'POLICY_DENIED', message: 'Unlock was cancelled.');
    locked = false;
    return const AdminUnlock(unlockedUntil: 1765181100);
  }

  @override
  Future<List<String>> environments(String repo) async => const ['production'];

  // Set to hold the next reads of the secrets back until it completes.
  Future<void>? secretsHeld;

  @override
  Future<List<SecretName>> secrets(String repo, SecretPlace place) async {
    await secretsHeld;
    return [...secretNames];
  }

  // Refuses saving a secret or variable, adding a webhook and starting a workflow with these
  // words, while set; `saveGate` holds them until it completes.
  String? saveRefusal;
  Completer<void>? saveGate;

  Future<void> _save(String call) async {
    await saveGate?.future;
    if (saveRefusal case final refusal?) throw BridgeError(code: 'GITHUB', message: refusal);
    calls.add(call);
  }

  @override
  Future<void> setSecret(String repo, SecretPlace place, String name, String value) async {
    await _save('set secret $name');
    secretNames.add(SecretName(name: name, updatedAt: '2026-12-08T10:00:00Z'));
  }

  @override
  Future<void> deleteSecret(String repo, SecretPlace place, String name) async {
    calls.add('delete secret $name');
    secretNames.removeWhere((each) => each.name == name);
  }

  @override
  Future<List<ActionsVariable>> variables(String repo, String? environment) async => const [
    ActionsVariable(name: 'NODE_VERSION', value: '22', updatedAt: '2026-11-01T10:00:00Z'),
  ];

  @override
  Future<void> setVariable(String repo, String? environment, String name, String value) =>
      _save('set variable $name');

  @override
  Future<void> deleteVariable(String repo, String? environment, String name) async =>
      calls.add('delete variable $name');

  @override
  Future<List<RepoCollaborator>> collaborators(String repo) async => [...people];

  @override
  Future<List<RepoInvitation>> invitations(String repo) async => const [
    RepoInvitation(id: 4, login: 'alan', role: 'write', createdAt: '2026-12-07T10:00:00Z'),
  ];

  @override
  Future<void> invite(String repo, String login, String role) async =>
      calls.add('invite $login as $role');

  @override
  Future<void> setRole(String repo, String login, String role) async =>
      calls.add('set $login to $role');

  @override
  Future<void> removeCollaborator(String repo, String login) async {
    calls.add('remove $login');
    people.removeWhere((each) => each.login == login);
  }

  @override
  Future<void> cancelInvitation(String repo, int id) async => calls.add('cancel invitation $id');

  // What the ruleset applies to, and its rules as GitHub sends them.
  var rulesetTarget = 'branch';
  var rulesetRules =
      '[\n  {\n    "type": "deletion"\n  },\n  {\n    "type": "non_fast_forward"\n  },\n  {\n    "parameters": {\n      "dismiss_stale_reviews_on_push": true,\n      "required_approving_review_count": 1\n    },\n    "type": "pull_request"\n  }\n]';

  RepoRuleset get _ruleset =>
      RepoRuleset(id: 1, name: 'Protect main', target: rulesetTarget, enforcement: 'active');

  @override
  Future<List<RepoRuleset>> rulesets(String repo) async => [_ruleset];

  @override
  Future<RulesetView> ruleset(String repo, int id) async => RulesetView(
    ruleset: _ruleset,
    conditions: '{\n  "ref_name": {\n    "exclude": [],\n    "include": [\n      "~DEFAULT_BRANCH",\n      "refs/heads/release/*"\n    ]\n  }\n}',
    rules: rulesetRules,
  );

  @override
  Future<void> setEnforcement(String repo, int id, String enforcement) async =>
      calls.add('ruleset $id $enforcement');

  @override
  Future<void> protectDefault(
    String repo, {
    required bool requirePullRequest,
    required bool blockForcePush,
  }) async => calls.add('protect default');

  // What started the newest run.
  var runEvent = 'push';

  @override
  Future<WorkflowRuns> runs(String repo, int page) async => WorkflowRuns(
    runs: [
      WorkflowRun(
        id: 31,
        name: 'CI',
        branch: 'main',
        event: runEvent,
        status: 'completed',
        conclusion: 'failure',
        createdAt: '2026-12-08T09:00:00Z',
        url: 'https://github.com/octo/notes/actions/runs/31',
      ),
      const WorkflowRun(
        id: 30,
        name: 'CI',
        branch: 'dev',
        event: 'push',
        status: 'in_progress',
        createdAt: '2026-12-08T08:00:00Z',
        url: 'https://github.com/octo/notes/actions/runs/30',
      ),
    ],
    more: false,
  );

  @override
  Future<void> rerunFailed(String repo, int id) async => calls.add('rerun $id');

  @override
  Future<void> cancelRun(String repo, int id) async => calls.add('cancel run $id');

  @override
  Future<List<RepoWorkflow>> workflows(String repo) async => const [
    RepoWorkflow(
      id: 5,
      name: 'Release',
      path: '.github/workflows/release.yml',
      dispatchable: true,
      inputs: [],
    ),
  ];

  @override
  Future<void> dispatch(
    String repo,
    int workflowId,
    String gitRef,
    List<(String, String)> inputs,
  ) => _save('dispatch $workflowId on $gitRef');

  @override
  Future<List<RepoHook>> hooks(String repo) async => const [
    RepoHook(
      id: 7,
      url: 'https://hooks.example.com/notes',
      events: ['push'],
      active: true,
      contentType: 'json',
      lastStatus: 200,
    ),
  ];

  @override
  Future<void> addHook(String repo, String url, {String? secret, required List<String> events}) =>
      _save('add hook $url');

  @override
  Future<void> deleteHook(String repo, int id) async => calls.add('delete hook $id');

  @override
  Future<void> pingHook(String repo, int id) async => calls.add('ping hook $id');

  @override
  Future<List<HookDelivery>> deliveries(String repo, int hookId) async => const [
    HookDelivery(
      id: 902,
      event: 'push',
      statusCode: 500,
      deliveredAt: '2026-12-08T09:30:00Z',
      redelivery: false,
    ),
    HookDelivery(
      id: 901,
      event: 'ping',
      statusCode: 200,
      deliveredAt: '2026-12-07T16:00:00Z',
      redelivery: false,
    ),
  ];

  @override
  Future<void> redeliver(String repo, int hookId, int deliveryId) async =>
      calls.add('redeliver $deliveryId to hook $hookId');

  @override
  Future<List<RepoDeployKey>> deployKeys(String repo) async => const [
    RepoDeployKey(id: 9, title: 'Backup server', readOnly: true, createdAt: '2026-09-01T10:00:00Z'),
  ];

  @override
  Future<void> addDeployKey(
    String repo,
    String title,
    String key, {
    required bool readOnly,
  }) async => calls.add('add key $title');

  @override
  Future<void> deleteDeployKey(String repo, int id) async => calls.add('delete key $id');

  @override
  Future<RepoSettingsView> repoSettings(String repo) async => settingsView;

  @override
  Future<RepoSettingsView> updateRepo(String repo, RepoSettingsChange change) async {
    calls.add('update ${change.visibility ?? 'settings'}');
    return settingsView;
  }

  @override
  Future<void> setTopics(String repo, List<String> topics) async =>
      calls.add('topics ${topics.join(',')}');

  @override
  Future<void> archive(String repo) async => calls.add('archive');
}

class FakePeople implements PeopleCalls {
  FakePeople({required this.onJoined});

  final ServerState Function(String server) onJoined;
  JoinLink? waiting;
  final joins = <(String, String, String)>[];
  final emailed = <String>[];
  var kept = 'device';
  final peerList = <Peer>[
    const Peer(id: 'p1', name: 'Grace Hopper', email: 'grace@example.com', githubLogin: 'grace-h'),
  ];
  final serverList = <ServerPerson>[
    const ServerPerson(
      user: 'ada',
      name: 'Ada',
      email: 'ada@example.com',
      admin: true,
      guest: false,
      devices: 2,
      invitePending: false,
      createdAt: 1765180800,
    ),
    const ServerPerson(
      user: 'alan',
      name: 'Alan Turing',
      email: 'alan@example.com',
      admin: false,
      guest: true,
      devices: 0,
      invitePending: true,
      createdAt: 1765180800,
    ),
  ];
  final removed = <String>[];

  @override
  JoinLink? takeJoinLink() {
    final link = waiting;
    waiting = null;
    return link;
  }

  @override
  JoinLink readJoinLink(String text) {
    final uri = Uri.tryParse(text);
    final server = uri?.queryParameters['server'];
    final code = uri?.queryParameters['code'];
    if (uri?.scheme != 'cortexmd' || server == null || code == null) {
      throw const BridgeError(code: 'PATH_INVALID', message: 'That isn’t a CortexMD invite link.');
    }
    return JoinLink(
      server: server,
      host: Uri.parse(server).host,
      code: code,
      reset: uri?.queryParameters['reset'] == '1',
      device: uri?.queryParameters['device'] == '1',
    );
  }

  @override
  void joinLinkArrived(String text) => waiting = readJoinLink(text);

  // Holds a join until completed, when set.
  Completer<void>? joinGate;

  @override
  Future<ServerState> joinServer(
    String server,
    String code,
    String password,
    String deviceName,
  ) async {
    await joinGate?.future;
    if (code == 'USED') {
      throw const BridgeError(
        code: 'NOT_FOUND',
        message: 'That link isn’t valid anymore: it was used or has expired. Ask for a new one.',
      );
    }
    if (password.length < 8) {
      throw const BridgeError(
        code: 'POLICY_DENIED',
        message: 'Use at least 8 characters for the password.',
      );
    }
    joins.add((server, code, deviceName));
    return onJoined(server);
  }

  // Codes signed in with from another device, as (server, code, device name).
  final codeJoins = <(String, String, String)>[];

  @override
  Future<ServerState> joinServerWithCode(String server, String code, String deviceName) async {
    if (code == 'USED') {
      throw const BridgeError(
        code: 'NOT_FOUND',
        message:
            'That code isn’t valid anymore: it was used, has expired or was mistyped. On your '
            'other device, choose Add a device again for a new one.',
      );
    }
    codeJoins.add((server, code, deviceName));
    return onJoined(server);
  }

  @override
  Future<void> signInByEmail(String server, String email) async => emailed.add(email);

  @override
  Future<List<ServerPerson>> serverPeople() async => [...serverList];

  @override
  Future<PersonInvite> invitePerson(String name, String email) async => const PersonInvite(
    user: 'new',
    link: 'cortexmd://join?server=https%3A%2F%2Fcortex.example.com&code=INVITE-1',
    emailed: false,
  );

  @override
  Future<PersonInvite> reinvitePerson(String user) async => const PersonInvite(
    user: 'alan',
    link: 'cortexmd://join?server=https%3A%2F%2Fcortex.example.com&code=INVITE-2',
    emailed: true,
  );

  @override
  Future<void> promotePerson(String user) async {}

  @override
  Future<void> removePerson(String user) async {
    removed.add(user);
    serverList.removeWhere((each) => each.user == user);
  }

  // What reading the Peers throws, when set.
  BridgeError? peersFailure;

  @override
  Future<PeerList> peers() async {
    final failure = peersFailure;
    if (failure != null) throw failure;
    return PeerList(peers: [...peerList], kept: kept);
  }

  @override
  Future<Peer> addPeer(String name, String email, {String? githubLogin}) async {
    final peer = Peer(
      id: 'p${peerList.length + 1}',
      name: name,
      email: email,
      githubLogin: githubLogin,
    );
    peerList.add(peer);
    return peer;
  }

  // Holds an edit back until it completes, then refuses it with `editFailure`, each while set.
  Future<void>? editHeld;
  String? editFailure;

  @override
  Future<Peer> editPeer(String id, {String? name, String? email, String? githubLogin}) async {
    await editHeld;
    if (editFailure case final failure?) {
      throw BridgeError(code: 'SERVER_OFFLINE', message: failure);
    }
    final at = peerList.indexWhere((each) => each.id == id);
    final old = peerList[at];
    final peer = Peer(
      id: id,
      name: name ?? old.name,
      email: email ?? old.email,
      githubLogin: githubLogin == null
          ? old.githubLogin
          : githubLogin.isEmpty
          ? null
          : githubLogin,
    );
    peerList[at] = peer;
    return peer;
  }

  @override
  Future<void> removePeer(String id) async => peerList.removeWhere((each) => each.id == id);
}
