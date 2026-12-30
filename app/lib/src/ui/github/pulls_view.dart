// A section's Pull requests (space-repos plan, Phase C; Phase D): those of its repositories as
// this device's mirror holds them, filtered by open, closed or merged, with the open one beside
// the list, New pull request, and a banner for a branch pushed in the last hour. Each part
// listens only to what it shows.
import 'package:flutter/material.dart';

import '../../rust/api/github_live.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/pulls_state.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import 'lock_parts.dart';
import 'lock_scope.dart';
import 'new_pull_dialog.dart';
import 'pull_detail.dart';
import 'pull_parts.dart';
import 'pushed_banner.dart';
import 'section_parts.dart';

class PullsView extends StatefulWidget {
  const PullsView({super.key, required this.workspace, required this.section});

  final Workspace workspace;
  // The section whose repositories it shows: `local` or `space:<slug>`.
  final String section;

  @override
  State<PullsView> createState() => _PullsViewState();
}

class _PullsViewState extends State<PullsView> {
  late final PullsState _pulls = widget.workspace.pullsOf(widget.section);

  @override
  void initState() {
    super.initState();
    _pulls.open();
  }

  String _emptyWords() => 'No ${_pulls.state.value} pull requests in ${_pulls.scope.covered}.';

  @override
  Widget build(BuildContext context) {
    final listing = SectionListing<PullSummary>(
      workspace: widget.workspace,
      list: _pulls,
      reading: 'Reading pull requests',
      empty: _emptyWords,
      emptyIcon: AppIcons.pullRequest,
      row: (context, pull) =>
          PullRow(pulls: _pulls, pull: pull, showRepo: _pulls.scope.repos.value.length >= 2),
    );
    return SectionFrame(
      title: 'Pull requests',
      filter: RepoFilter(scope: _pulls.scope, onChoose: _pulls.chooseRepo),
      actions: [RefreshButton(refresh: _pulls.refresh)],
      main: WhenScopeEditable(
        workspace: widget.workspace,
        scope: _pulls.scope,
        builder: (context, editable) => lockedTip(
          editable: editable,
          child: LabelButton(
            'New pull request',
            tone: ButtonTone.primary,
            spoken: editable ? null : 'New pull request, read only',
            onPressed: editable ? () => _newPull() : null,
          ),
        ),
      ),
      lock: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SectionLockBar(workspace: widget.workspace, scope: _pulls.scope),
          PushedBanner(
            branches: _pulls.pushed,
            onCreate: _createPull,
            onEdit: _newPull,
            onDismiss: _pulls.dismissPushed,
          ),
        ],
      ),
      options: Align(
        alignment: Alignment.centerLeft,
        child: ValueListenableBuilder<String>(
          valueListenable: _pulls.state,
          builder: (context, state, _) => ChoiceStrip<String>(
            label: 'Which pull requests',
            values: const ['open', 'closed', 'merged'],
            nameOf: (each) => switch (each) {
              'open' => 'Open',
              'closed' => 'Closed',
              _ => 'Merged',
            },
            chosen: state,
            onChosen: _pulls.showState,
            scrolls: true,
          ),
        ),
      ),
      body: ListWithDetail(
        selected: _pulls.selected,
        list: listing,
        // Wide enough for a diff.
        detailWidth: 560,
        detail: (selected) => PullDetailPane(
          key: ValueKey(selected),
          workspace: widget.workspace,
          pulls: _pulls,
          pull: selected,
        ),
      ),
    );
  }

  // The banner's one click: the pull request for `branch` with the dialog's defaults. A
  // read-only repository opens the dialog instead, which says so and offers to unlock it.
  Future<void> _createPull(BranchInfo branch) async {
    if (!widget.workspace.repoLocks.editable(branch.repo)) return _newPull(branch);
    final made = await createPullQuickly(widget.workspace, section: widget.section, branch: branch);
    if (made != null) _pulls.dismissPushed(branch);
  }

  // The New pull request dialog, for `branch` when the banner offered one.
  Future<void> _newPull([BranchInfo? branch]) async {
    final repos = _pulls.scope.repos.value;
    final repo = branch?.repo ?? startRepo(widget.workspace, repos, _pulls.scope.repo.value);
    if (repo == null) return;
    await showNewPull(
      context,
      widget.workspace,
      section: widget.section,
      repos: repos,
      repo: repo,
      head: branch?.name,
      onMade: branch == null ? null : () => _pulls.dismissPushed(branch),
    );
  }
}
