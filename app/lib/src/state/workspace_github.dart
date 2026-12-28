part of 'workspace.dart';

// GitHub: each section's Issues, Pull requests, Code, CI runs and linked repositories.
mixin _WorkspaceGitHub on _WorkspaceCore {
  // The Issues of `section`, made on first asking.
  IssuesState issuesOf(String section) => _issues.putIfAbsent(
    section,
    () => IssuesState(backend.github, section, () => links.of(section), backend.device),
  );

  // What the sidebar calls `section`.
  String _sectionName(String section) =>
      sidebar.section(section)?.name ?? spaceOf(section)?.name ?? 'Local';

  // Opens `section`'s Issues in its own tab, as a Board or a List when `board` says.
  void openIssues([String section = localSection, bool? board]) {
    if (board != null) issuesOf(section).showMode(board ? IssuesMode.board : IssuesMode.list);
    tabs.openView(IssuesTarget(section, _sectionName(section)));
  }

  void openAdmin(String repo) => tabs.openView(AdminTarget(repo));

  T _listOf<T extends SectionList<Object?>>(String kind, String section, T Function() make) =>
      _lists.putIfAbsent('$kind:$section', make) as T;

  // `section`'s Pull requests, Branches and CI runs, made on first asking.
  PullsState pullsOf(String section) =>
      _listOf('pulls', section, () => PullsState(backend.github, section, () => links.of(section)));

  BranchesState branchesOf(String section) => _listOf(
    'branches',
    section,
    () => BranchesState(backend.github, section, () => links.of(section)),
  );

  RunsState runsOf(String section) =>
      _listOf('runs', section, () => RunsState(backend.github, section, () => links.of(section)));

  void openPulls(String section) => tabs.openView(PullsTarget(section, _sectionName(section)));

  CodeState codeOf(String section) =>
      _codes.putIfAbsent(section, () => CodeState(branchesOf(section)));

  // Opens `section`'s Code at the strip's `item`, else where it was left.
  void openCode(String section, [CodeItem? item]) {
    final code = codeOf(section);
    if (item != null) code.item.value = item;
    code.adopted = true;
    tabs.openView(CodeTarget(section, _sectionName(section), code.item.value));
  }

  void openRuns(String section) => tabs.openView(RunsTarget(section, _sectionName(section)));

  // `run`'s jobs and logs in `section`'s run tab.
  void openRun(String section, String repo, int run, [String? workflow]) =>
      tabs.openView(RunDetailTarget(section, _sectionName(section), repo, run, workflow));

  // `section`'s Pull requests with `pull` open beside the list.
  void openPull(String section, String pull) {
    pullsOf(section).show(pull);
    openPulls(section);
  }

  // The Files changed of `pull`, new ones read at `headSha`. Two views share it, so neither
  // misses the other's words, and one left with words or on its way to GitHub comes back.
  ReviewState reviewOf(String pull, String headSha) {
    final left = _reviews[pull];
    if (left != null && (left.inUse || left.views > 0)) return left..views += 1;
    left?.dispose();
    return _reviews[pull] = ReviewState(
      github: backend.github,
      pull: pull,
      headSha: headSha,
      sync: sync.view,
    )..views = 1;
  }

  // A view over `review` closed: it is kept only for the words it holds or is sending.
  void reviewLeft(ReviewState review) {
    review.views -= 1;
    if (review.views > 0) return;
    if (review.inUse) {
      unawaited(review.keep());
      return;
    }
    review.dispose();
    if (_reviews[review.pull] == review) _reviews.remove(review.pull);
  }

  // Writes unsent review words to the device now; the pull requests whose words it couldn't
  // within `limit`.
  Future<List<String>> keepReviews([Duration limit = const Duration(seconds: 3)]) async {
    final reviews = [..._reviews.values];
    final kept = await Future.wait([
      for (final review in reviews) review.keep().timeout(limit, onTimeout: () => false),
    ]);
    return [
      for (final (at, review) in reviews.indexed)
        if (!kept[at]) review.pull,
    ];
  }

  // The pull requests with words that would be lost under another account: they couldn't be
  // kept under the one they were written as. Those of no known account go along instead.
  Future<List<String>> reviewsLostOnSwitch() async => [
    for (final pull in await keepReviews())
      if (_reviews[pull]?.keeper.account != null) pull,
  ];

  // Opens a github.com page in the browser; where that can't be, copies its link instead.
  Future<void> openOnGitHub(String url) async {
    try {
      await backend.openGitHubLink(url);
    } on BridgeError catch (error) {
      if (error.code != 'UNSUPPORTED') {
        notices.error(error.message);
        return;
      }
      await Clipboard.setData(ClipboardData(text: url));
      notices.say('Link copied. Paste it into your browser to open it.');
    }
  }

  // The token or the link set Settings changed: the sidebar and any open views read again.
  // `removed` when the account is gone from this device, and its unsent reviews with it.
  Future<void> githubSettingsChanged({bool removed = false}) async {
    final left = await Future.wait([for (final review in _reviews.values) review.accountChanged()]);
    if (left.nonNulls.firstOrNull case final account? when !removed) {
      notices.say('Your unsent review comments are kept on this device for $account.');
    }
    await links.read();
    unawaited(repoLocks.read());
    for (final issues in _issues.values) {
      issues.tokenChanged();
    }
    for (final list in _lists.values) {
      list.tokenChanged();
    }
  }

  // Links `repos` to `section`; throws the words of what refuses it, for the picker to show.
  Future<void> linkRepos(String section, List<String> repos) async {
    await links.link(section, repos);
    notices.say('Linked ${repos.join(', ')} to ${_sectionName(section)}.');
  }

  Future<void> unlinkRepo(String section, String repo) async {
    try {
      await links.unlink(section, repo);
      notices.say('Unlinked $repo from ${_sectionName(section)}.');
    } on Object catch (error) {
      notices.error('Couldn’t unlink $repo. ${failureWords(error)}');
    }
  }
}
