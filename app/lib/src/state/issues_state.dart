// A section's Issues view state (docs/04 §3): its repositories, List or Board, the filters, what
// the mirror holds for them, the last refresh, and the issue open beside the list. Each is
// its own listenable, so a filter change redraws the listing alone (docs/05 §6).
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/device_store.dart';
import '../core/github_calls.dart';
import '../rust/api/github.dart';

enum IssuesMode { list, board }

// What the listing shows.
@immutable
sealed class IssuesShown {
  const IssuesShown();
}

class IssuesReading extends IssuesShown {
  const IssuesReading();
}

// Nothing to show until there is a token or a linked repository; `words` say which.
class IssuesSetup extends IssuesShown {
  const IssuesSetup(this.words, {this.inSettings = false});

  final String words;
  // Whether Settings is where to fix it.
  final bool inSettings;
}

class IssuesFailed extends IssuesShown {
  const IssuesFailed(this.words);

  final String words;
}

class IssuesList extends IssuesShown {
  const IssuesList(this.issues);

  final List<IssueSummary> issues;
}

class IssuesBoard extends IssuesShown {
  const IssuesBoard(this.board);

  final IssueBoard board;
}

// One section's Issues and Board (`local` or `space:<slug>`), over the repositories it links.
class IssuesState {
  IssuesState(this._github, this.section, this._linked, [this._store]);

  final GitHubCalls _github;
  final String section;
  // The section's links as the workspace knows them now.
  final List<String> Function() _linked;
  final DeviceStore? _store;
  // The section's repositories as the view last opened.
  final repos = ValueNotifier<List<String>>(const []);
  // The repository filter; null reads every repository of the section.
  final repo = ValueNotifier<String?>(null);
  final mode = ValueNotifier<IssuesMode>(IssuesMode.list);
  // open, closed or all.
  final state = ValueNotifier<String>('open');
  final label = ValueNotifier<String?>(null);
  final shown = ValueNotifier<IssuesShown>(const IssuesReading());
  final status = ValueNotifier<GitHubStatus?>(null);
  final projects = ValueNotifier<List<IssueProject>>(const []);
  // The Board's project chosen for this section; null until one is, then the first shows.
  late final project = ValueNotifier<String?>(_store?.read(_projectKey) as String?);
  // The issue open beside the listing.
  final selected = ValueNotifier<String?>(null);
  // Counts the mirror's changes, for the open issue to read again.
  final revision = ValueNotifier<int>(0);
  var _reading = 0;
  var _opened = false;

  String get _projectKey => 'issues-project:$section';

  // The repositories a read covers: the filter's one, else all of the section's.
  List<String> get _scope => switch (repo.value) {
    final chosen? => [chosen],
    null => repos.value,
  };

  // Reads the section's repositories, then their issues.
  Future<void> open() async {
    final GitHubSettings settings;
    try {
      settings = await _github.settings();
    } on Object catch (error) {
      shown.value = IssuesFailed('Couldn’t read the GitHub settings. ${failureWords(error)}');
      return;
    }
    _opened = true;
    final linked = _linked();
    if (!listEquals(linked, repos.value)) repos.value = linked;
    if (!linked.contains(repo.value)) repo.value = null;
    if (settings.token == 'none') {
      shown.value = const IssuesSetup(
        'Add a GitHub token in Settings → Advanced to bring in issues.',
        inSettings: true,
      );
      return;
    }
    if (linked.isEmpty) {
      shown.value = const IssuesSetup(
        'No repositories are linked here. Link one from this section’s ⋯ menu.',
      );
      return;
    }
    _readStatus();
    await _readProjects();
    await reload();
  }

  // The section's links changed: a view that has been open reads its repositories again.
  void linksChanged() {
    if (_opened && !listEquals(_linked(), repos.value)) open();
  }

  // The token changed: a view that has been open reads again.
  void tokenChanged() {
    if (_opened) open();
  }

  Future<void> _readStatus() async {
    try {
      status.value = await _github.status();
    } on Object catch (error) {
      debugPrint('Couldn’t read the GitHub status: ${failureWords(error)}');
    }
  }

  // The projects linked to any of the section's repositories, whatever the filter says.
  Future<void> _readProjects() async {
    try {
      projects.value = await _github.projects(repos.value);
    } on Object catch (error) {
      projects.value = const [];
      debugPrint('Couldn’t read the projects: ${failureWords(error)}');
    }
  }

  // Reads the listing for the filters now; a newer read wins.
  Future<void> reload() async {
    final scope = _scope;
    if (!_opened || scope.isEmpty) return;
    final reading = ++_reading;
    try {
      final IssuesShown next = mode.value == IssuesMode.list
          ? IssuesList(await _github.issues(scope, state.value, label: label.value))
          : IssuesBoard(await _github.board(scope, project: activeProject?.id));
      if (reading == _reading) shown.value = next;
    } on Object catch (error) {
      if (reading == _reading) shown.value = IssuesFailed(failureWords(error));
    }
  }

  // Filters to one repository, or null for all of them.
  void chooseRepo(String? chosen) {
    if (chosen == repo.value) return;
    repo.value = chosen;
    label.value = null;
    selected.value = null;
    shown.value = const IssuesReading();
    reload();
  }

  // The Board's project: the one chosen if it is still linked, else the first.
  IssueProject? get activeProject =>
      projects.value.where((each) => each.id == project.value).firstOrNull ??
      projects.value.firstOrNull;

  void chooseProject(String id) {
    if (id == activeProject?.id) return;
    project.value = id;
    _store?.write(_projectKey, id);
    reload();
  }

  void showMode(IssuesMode next) {
    if (next == mode.value) return;
    mode.value = next;
    reload();
  }

  void showState(String next) {
    if (next == state.value) return;
    state.value = next;
    reload();
  }

  void showLabel(String? next) {
    if (next == label.value) return;
    label.value = next;
    reload();
  }

  // The Board's project, when its Status can be changed from here.
  IssueProject? get movableProject {
    final project = activeProject;
    return project != null && project.canUpdate ? project : null;
  }

  // Moves a Board card to the column `to` (null for No status) at once, queuing the Status
  // change. If it can't be queued, the Board goes back as it was and the error is rethrown.
  Future<void> moveCard(IssueSummary card, String? to) async {
    final project = movableProject;
    final before = shown.value;
    if (project == null || before is! IssuesBoard) return;
    final moved = IssueSummary(
      issue: card.issue,
      title: card.title,
      state: card.state,
      labels: card.labels,
      assignees: card.assignees,
      updatedAt: card.updatedAt,
      pending: true,
    );
    final optimistic = IssuesBoard(
      IssueBoard(
        columns: [
          for (final column in before.board.columns)
            IssueColumn(
              name: column.name,
              issues: [
                if (column.name == to) moved,
                for (final each in column.issues)
                  if (each.issue != card.issue) each,
              ],
            ),
        ],
      ),
    );
    shown.value = optimistic;
    try {
      await _github.setStatus(card.issue, project.id, to);
    } on Object {
      // A Board read since then already shows what the mirror holds.
      if (identical(shown.value, optimistic)) shown.value = before;
      rethrow;
    }
  }

  // Sends queued edits and refreshes now.
  Future<void> refresh() async {
    try {
      status.value = await _github.refresh();
    } on Object catch (error) {
      shown.value = IssuesFailed('Couldn’t refresh from GitHub. ${failureWords(error)}');
      return;
    }
    await reload();
  }

  // The mirror changed: the listing and the open issue read again.
  void mirrorChanged() {
    revision.value++;
    reload();
  }

  // A `github-status` event's payload.
  void statusHeard(String payload) {
    final decoded = jsonDecode(payload);
    if (decoded is! Map) return;
    final problem = decoded['problem'];
    status.value = GitHubStatus(
      refreshing: decoded['refreshing'] == true,
      lastRefreshed: decoded['lastRefreshed'] as int?,
      problem: problem is Map
          ? GitHubProblem(
              kind: problem['kind'] as String? ?? 'failed',
              repo: problem['repo'] as String?,
              message: problem['message'] as String?,
            )
          : null,
      statusMoves: decoded['statusMoves'] == true,
    );
  }

  // The labels the listed issues carry, for the label filter.
  List<String> get labels {
    final shownNow = shown.value;
    final issues = switch (shownNow) {
      IssuesList(:final issues) => issues,
      IssuesBoard(:final board) => [for (final column in board.columns) ...column.issues],
      _ => const <IssueSummary>[],
    };
    return {for (final issue in issues) ...issue.labels, ?label.value}.toList()..sort();
  }

  String? get problem => problemWords(status.value?.problem);
}
