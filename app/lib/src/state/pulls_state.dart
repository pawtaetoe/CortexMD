// A section's Pull requests (space-repos plan, Phase C): the mirror's pull requests of its
// repositories filtered by open, closed or merged, and the one open beside the list. Each part
// is its own listenable, so a filter change redraws the listing alone.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/github_pulls.dart';
import 'section_scope.dart';

class PullsState extends SectionList<PullSummary> {
  PullsState(super.github, super.section, super.linked) : super(what: 'pull requests');

  // open, closed or merged.
  final state = ValueNotifier<String>('open');
  // The pull request open beside the listing, as `owner/name#number`.
  final selected = ValueNotifier<String?>(null);
  // Counts the mirror's changes, for the open pull request to read again.
  final revision = ValueNotifier<int>(0);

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
