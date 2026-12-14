// A section's Pull requests (space-repos plan, Phase C): the mirror's pull requests of its
// repositories filtered by open, closed or merged, and the one open beside the list. Each part
// is its own listenable, so a filter change redraws the listing alone.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/github_calls.dart';
import '../rust/api/github_live.dart';
import '../rust/api/github_pulls.dart';
import 'section_scope.dart';

// How recently a push still gets its banner.
const pushedWithin = Duration(hours: 1);

class PullsState extends SectionList<PullSummary> {
  PullsState(super.github, super.section, super.linked) : super(what: 'pull requests');

  // open, closed or merged.
  final state = ValueNotifier<String>('open');
  // The pull request open beside the listing, as `owner/name#number`.
  final selected = ValueNotifier<String?>(null);
  // Counts the mirror's changes, for the open pull request to read again.
  final revision = ValueNotifier<int>(0);

  // Branches pushed in the last hour with no pull request yet, as github.com offers a
  // "Compare & pull request" for, newest first. Empty offline, which is no loss.
  final pushed = ValueNotifier<List<BranchInfo>>(const []);
  final _dismissed = <String>{};

  @override
  Future<void> open() async {
    await super.open();
    unawaited(readPushed());
  }

  Future<void> readPushed() async {
    final now = DateTime.now().toUtc();
    final repos = scope.reads;
    try {
      final recent = <BranchInfo>[];
      for (final repo in repos) {
        for (final branch in await github.branches(repo)) {
          final at = DateTime.tryParse(branch.committedAt);
          if (!branch.isDefault && at != null && now.difference(at) < pushedWithin) {
            recent.add(branch);
          }
        }
      }
      // Only a read of the open pull requests can say which already have one.
      final taken = recent.isEmpty
          ? const <String>{}
          : {
              for (final pull in await github.pulls(repos, 'open'))
                '${issueRepo(pull.pull)}:${pull.head}',
            };
      recent.sort((a, b) => b.committedAt.compareTo(a.committedAt));
      pushed.value = [
        for (final branch in recent)
          if (!taken.contains('${branch.repo}:${branch.name}') &&
              !_dismissed.contains('${branch.repo}:${branch.name}'))
            branch,
      ];
    } on Object catch (error) {
      if (!isOffline(error)) debugPrint('Couldn’t read the recently pushed branches: $error');
      pushed.value = const [];
    }
  }

  // Takes the banner for `branch` away.
  void dismissPushed(BranchInfo branch) {
    _dismissed.add('${branch.repo}:${branch.name}');
    pushed.value = [
      for (final each in pushed.value)
        if (each != branch) each,
    ];
  }

  @override
  Future<List<PullSummary>> read(List<String> repos) => github.pulls(repos, state.value);

  @override
  void filterChanged() => selected.value = null;

  void showState(String next) {
    if (next == state.value) return;
    state.value = next;
    selected.value = null;
    shown.value = const ShownReading();
    reload();
  }

  @override
  Future<void> refresh() async {
    try {
      await github.refresh();
    } on Object catch (error) {
      shown.value = ShownFailed('Couldn’t refresh from GitHub. ${failureWords(error)}');
      return;
    }
    await reload();
  }

  // The mirror changed: the listing and the open pull request read again.
  void mirrorChanged() {
    revision.value++;
    reload();
  }

  // Shows `pull` open beside the list, among the open ones as a branch's link means.
  void show(String pull) {
    if (state.value != 'open') {
      state.value = 'open';
      shown.value = const ShownReading();
      reload();
    }
    selected.value = pull;
  }
}
