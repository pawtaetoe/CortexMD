// The Issues view's state (docs/04 §3): which repository, List or Board, the filters, what
// the mirror holds for them, the last refresh, and the issue open beside the list. Each is
// its own listenable, so a filter change redraws the listing alone (docs/05 §6).
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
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

// Nothing to show until Settings has a token or repositories; `words` say which.
class IssuesSetup extends IssuesShown {
  const IssuesSetup(this.words);

  final String words;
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

class IssuesState {
  IssuesState(this._github);

  final GitHubCalls _github;
  final repos = ValueNotifier<List<String>>(const []);
  final repo = ValueNotifier<String?>(null);
  final mode = ValueNotifier<IssuesMode>(IssuesMode.list);
  // open, closed or all.
  final state = ValueNotifier<String>('open');
  final label = ValueNotifier<String?>(null);
  final shown = ValueNotifier<IssuesShown>(const IssuesReading());
  final status = ValueNotifier<GitHubStatus?>(null);
  final projects = ValueNotifier<List<IssueProject>>(const []);
  // The issue open beside the listing.
  final selected = ValueNotifier<String?>(null);
  // Counts the mirror's changes, for the open issue to read again.
  final revision = ValueNotifier<int>(0);
  // Whether Settings has a repository to bring in, so Issues is offered at all.
  final connected = ValueNotifier<bool>(false);
  var _reading = 0;

  // Reads whether a repository is connected; without the settings, Issues stays hidden.
  Future<void> readConnected() async {
    try {
      final settings = await _github.settings();
      repos.value = settings.repos;
      connected.value = settings.repos.isNotEmpty;
    } on Object catch (error) {
      debugPrint('Couldn’t read the GitHub settings: ${failureWords(error)}');
    }
  }

  // Reads Settings' repositories, then the first one's issues.
  Future<void> open() async {
    final GitHubSettings settings;
    try {
      settings = await _github.settings();
    } on Object catch (error) {
      shown.value = IssuesFailed('Couldn’t read the GitHub settings. ${failureWords(error)}');
      return;
    }
    repos.value = settings.repos;
    connected.value = settings.repos.isNotEmpty;
    if (settings.token == 'none') {
      shown.value = const IssuesSetup(
        'Add a GitHub token in Settings → Advanced to bring in issues.',
      );
      return;
    }
    if (settings.repos.isEmpty) {
      shown.value = const IssuesSetup(
        'Choose the repositories to bring in, in Settings → Advanced.',
      );
      return;
    }
    if (!settings.repos.contains(repo.value)) repo.value = settings.repos.first;
    _readStatus();
    await _readProjects();
    await reload();
  }

  Future<void> _readStatus() async {
    try {
      status.value = await _github.status();
    } on Object catch (error) {
      debugPrint('Couldn’t read the GitHub status: ${failureWords(error)}');
    }
  }

  Future<void> _readProjects() async {
    final chosen = repo.value;
    if (chosen == null) return;
    try {
      projects.value = await _github.projects([chosen]);
    } on Object catch (error) {
      projects.value = const [];
      debugPrint('Couldn’t read the projects: ${failureWords(error)}');
    }
  }

  // Reads the listing for the filters now; a newer read wins.
  Future<void> reload() async {
    final chosen = repo.value;
    if (chosen == null) return;
    final reading = ++_reading;
    try {
      final IssuesShown next = mode.value == IssuesMode.list
          ? IssuesList(await _github.issues([chosen], state.value, label: label.value))
          : IssuesBoard(await _github.board([chosen], project: projects.value.firstOrNull?.id));
      if (reading == _reading) shown.value = next;
    } on Object catch (error) {
      if (reading == _reading) shown.value = IssuesFailed(failureWords(error));
    }
  }

  void chooseRepo(String chosen) {
    if (chosen == repo.value) return;
    repo.value = chosen;
    label.value = null;
    selected.value = null;
    shown.value = const IssuesReading();
    _readProjects().then((_) => reload());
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
    final project = projects.value.firstOrNull;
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
    if (repo.value != null) reload();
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
