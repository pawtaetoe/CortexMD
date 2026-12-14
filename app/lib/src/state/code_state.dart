// A section's Code tab (Phase D): which strip item shows and which branch Files and Commits
// read. The repository and the branch list are the section's Branches, so one filter serves
// the whole tab.
import 'package:flutter/foundation.dart';

import '../rust/api/github_live.dart';
import 'branches_state.dart';
import 'section_scope.dart';
import 'tabs_state.dart';

class CodeState {
  CodeState(this.branches) {
    branches.scope.repo.addListener(_repoChanged);
  }

  final BranchesState branches;
  final item = ValueNotifier(CodeItem.files);
  // The branch chosen; null reads the repository's default.
  final branch = ValueNotifier<String?>(null);
  // Bumped by Refresh, so Files, Commits and Releases read again.
  final refreshed = ValueNotifier(0);
  // Whether a view has taken over `item` yet, so a reopened tab keeps the strip where it was.
  var adopted = false;

  Future<void> refresh() async {
    await branches.refresh();
    refreshed.value++;
  }

  // Another repository has its own branches.
  void _repoChanged() => branch.value = null;

  String? get repo => branches.scope.repo.value;

  // The branch Files and Commits read: the chosen one, else the repository's default.
  String? get branchName {
    final chosen = branch.value;
    if (chosen != null) return chosen;
    final shown = branches.shown.value;
    if (shown is! ShownReady<BranchInfo>) return null;
    final listed = shown.items;
    return (listed.where((each) => each.isDefault).firstOrNull ?? listed.firstOrNull)?.name;
  }

  // Takes the item a tab opened at, once; later tabs of the section keep what was chosen.
  void adopt(CodeItem opened) {
    if (adopted) return;
    adopted = true;
    item.value = opened;
  }
}
