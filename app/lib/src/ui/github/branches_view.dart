// A section's Branches (space-repos plan, Phase C): one repository's branches read live from
// GitHub, each with its last commit, whether it is protected, how far it is from the default
// branch, and a link to its open pull request. They need a connection and are never kept.
import 'package:flutter/material.dart';

import '../../core/github_calls.dart';
import '../../rust/api/github_live.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/branches_state.dart';
import '../../state/section_scope.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'branch_actions.dart';
import 'github_words.dart';
import 'issue_parts.dart';
import 'lock_parts.dart';
import 'lock_scope.dart';
import 'new_pull_dialog.dart';
import 'section_parts.dart';
import 'status_chip.dart';

class BranchesView extends StatefulWidget {
  const BranchesView({super.key, required this.workspace, required this.section});

  final Workspace workspace;
  // The section whose repositories it shows: `local` or `space:<slug>`.
  final String section;

  @override
  State<BranchesView> createState() => _BranchesViewState();
}

class _BranchesViewState extends State<BranchesView> {
  late final BranchesState _branches = widget.workspace.branchesOf(widget.section);

  @override
  void initState() {
    super.initState();
    _branches.open();
  }

  // The branches as last read, if they have been.
  List<BranchInfo> get _listed => switch (_branches.shown.value) {
    ShownReady(:final items) => items,
    _ => const [],
  };

  String? get _repo => _branches.scope.reads.firstOrNull;

  Future<void> _newBranch() async {
    final repo = _repo;
    final listed = _listed;
    if (repo == null || listed.isEmpty) return;
    final start = listed.firstWhere((each) => each.isDefault, orElse: () => listed.first);
    await showNewBranch(
      context,
      widget.workspace,
      repo: repo,
      branches: [for (final each in listed) each.name],
      start: start.name,
      onMade: _branches.reload,
    );
  }

  void _newPull(BranchInfo branch) {
    final repo = _repo;
    if (repo == null) return;
    showNewPull(
      context,
      widget.workspace,
      section: widget.section,
      repos: _branches.scope.repos.value,
      repo: repo,
      head: branch.name,
    );
  }

  Future<void> _delete(BranchInfo branch) async {
    final repo = _repo;
    if (repo == null) return;
    await deleteBranchWithRestore(
      context,
      widget.workspace,
      repo: repo,
      name: branch.name,
      onChanged: (_) => _branches.reload(),
    );
  }

  @override
  Widget build(BuildContext context) => SectionFrame(
    title: 'Branches',
    filter: RepoFilter(scope: _branches.scope, onChoose: _branches.chooseRepo, allowAll: false),
    actions: [
      WhenScopeEditable(
        workspace: widget.workspace,
        scope: _branches.scope,
        builder: (context, editable) => lockedTip(
          editable: editable,
          child: LabelButton(
            'New branch',
            spoken: editable ? null : 'New branch, read only',
            onPressed: editable ? _newBranch : null,
          ),
        ),
      ),
      RefreshButton(refresh: _branches.refresh),
    ],
    lock: SectionLockBar(workspace: widget.workspace, scope: _branches.scope),
    body: SectionListing<BranchInfo>(
      workspace: widget.workspace,
      list: _branches,
      reading: 'Reading branches',
      empty: () => 'No branches in ${_branches.scope.covered}.',
      emptyIcon: AppIcons.gitBranch,
      row: (context, branch) {
        final open = _branches.openPulls.value[branch.name];
        return BranchRow(
          workspace: widget.workspace,
          branch: branch,
          pull: open,
          onOpenPull: (pull) => widget.workspace.openPull(widget.section, pull.pull),
          onNewPull: branch.isDefault || open != null ? null : () => _newPull(branch),
          onDelete: canDeleteBranch(branch) ? () => _delete(branch) : null,
        );
      },
    ),
  );
}

class BranchRow extends StatelessWidget {
  const BranchRow({
    super.key,
    required this.workspace,
    required this.branch,
    required this.pull,
    required this.onOpenPull,
    this.onNewPull,
    this.onDelete,
  });

  final Workspace workspace;
  final BranchInfo branch;
  // The branch's open pull request, if it has one.
  final PullSummary? pull;
  final ValueChanged<PullSummary> onOpenPull;
  // Opens a pull request from the branch; null for the default branch and one with a pull request.
  final VoidCallback? onNewPull;
  // Deletes the branch; null for the default and protected branches.
  final VoidCallback? onDelete;

  String? get _distance {
    final (ahead, behind) = (branch.ahead, branch.behind);
    if (ahead == null || behind == null) return null;
    if (ahead == 0 && behind == 0) return 'Up to date';
    return '$ahead ahead, $behind behind';
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final detail = TextStyle(fontSize: Font.small, color: palette.muted);
    final sha = branch.sha.length > 7 ? branch.sha.substring(0, 7) : branch.sha;
    final open = pull;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.snug),
      child: Semantics(
        container: true,
        label:
            'Branch ${branch.name}${branch.isDefault ? ', default' : ''}'
            '${branch.protected ? ', protected' : ''}',
        child: Row(
          children: [
            Icon(AppIcons.gitBranch, size: 16, color: palette.muted),
            const SizedBox(width: Space.sm),
            // The actions go under the branch where they don't fit beside it.
            Expanded(
              child: Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: Space.sm,
                runSpacing: Space.xs,
                children: [
                  Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      RowTitle(
                        branch.name,
                        weight: branch.isDefault ? FontWeight.w600 : FontWeight.w400,
                      ),
                      const SizedBox(height: Space.xs),
                      Wrap(
                        spacing: Space.xs,
                        runSpacing: Space.xs,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        children: [
                          if (branch.isDefault)
                            const StatusChip(icon: AppIcons.defaultBranch, text: 'Default'),
                          if (branch.protected)
                            const StatusChip(icon: AppIcons.protectedBranch, text: 'Protected'),
                          if (_distance case final distance?)
                            StatusChip(icon: AppIcons.aheadBehind, text: distance),
                          Text(
                            'Last commit $sha, ${agoWords(branch.committedAt, DateTime.now())}',
                            style: detail,
                          ),
                        ],
                      ),
                    ],
                  ),
                  if (open != null || onNewPull != null || onDelete != null)
                    Wrap(
                      crossAxisAlignment: WrapCrossAlignment.center,
                      spacing: Space.xs,
                      children: [
                        if (open != null)
                          Pressable(
                            label: 'Open pull request ${open.title}',
                            onPressed: () => onOpenPull(open),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                Icon(AppIcons.pullRequest, size: 15, color: palette.accent),
                                const SizedBox(width: Space.xs),
                                Flexible(
                                  child: ExcludeSemantics(
                                    child: Text(
                                      'Pull request ${issueNumber(open.pull)}',
                                      style: TextStyle(
                                        fontSize: Font.ui,
                                        color: palette.accentText,
                                      ),
                                    ),
                                  ),
                                ),
                              ],
                            ),
                          ),
                        if (onNewPull != null)
                          LockedPressable(
                            workspace: workspace,
                            repo: branch.repo,
                            label: 'New pull request from ${branch.name}',
                            onPressed: onNewPull,
                            child: ExcludeSemantics(
                              child: Text(
                                'New pull request',
                                style: TextStyle(fontSize: Font.ui, color: palette.accentText),
                              ),
                            ),
                          ),
                        if (onDelete != null)
                          LockedPressable(
                            workspace: workspace,
                            repo: branch.repo,
                            label: 'Delete branch ${branch.name}',
                            onPressed: onDelete,
                            child: Icon(AppIcons.delete, size: 18, color: palette.muted),
                          ),
                      ],
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
