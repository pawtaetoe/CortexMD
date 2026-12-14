// A section's Branches (space-repos plan, Phase C): one repository's branches read live from
// GitHub, each with its last commit, whether it is protected, how far it is from the default
// branch, and a link to its open pull request. They need a connection and are never kept.
import 'package:flutter/material.dart';

import '../../core/github_calls.dart';
import '../../rust/api/github_live.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/branches_state.dart';
import '../../state/workspace.dart';
import '../pressable.dart';
import '../tokens.dart';
import 'github_words.dart';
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

  @override
  Widget build(BuildContext context) => SectionFrame(
    title: 'Branches',
    filter: RepoFilter(scope: _branches.scope, onChoose: _branches.chooseRepo, allowAll: false),
    actions: [RefreshButton(refresh: _branches.refresh)],
    body: SectionListing<BranchInfo>(
      workspace: widget.workspace,
      list: _branches,
      reading: 'Reading branches',
      empty: () => 'No branches in ${_branches.scope.covered}.',
      emptyIcon: Icons.account_tree_outlined,
      row: (context, branch) => BranchRow(
        branch: branch,
        pull: _branches.openPulls.value[branch.name],
        onOpenPull: (pull) => widget.workspace.openPull(widget.section, pull.pull),
      ),
    ),
  );
}

class BranchRow extends StatelessWidget {
  const BranchRow({super.key, required this.branch, required this.pull, required this.onOpenPull});

  final BranchInfo branch;
  // The branch's open pull request, if it has one.
  final PullSummary? pull;
  final ValueChanged<PullSummary> onOpenPull;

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
            Icon(Icons.account_tree_outlined, size: 16, color: palette.muted),
            const SizedBox(width: Space.sm),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    branch.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: Font.ui + 1,
                      fontWeight: branch.isDefault ? FontWeight.w600 : FontWeight.w400,
                      color: palette.text,
                    ),
                  ),
                  const SizedBox(height: Space.xs),
                  Wrap(
                    spacing: Space.xs,
                    runSpacing: Space.xs,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      if (branch.isDefault)
                        const StatusChip(icon: Icons.star_outline, text: 'Default'),
                      if (branch.protected)
                        const StatusChip(icon: Icons.lock_outline, text: 'Protected'),
                      if (_distance case final distance?)
                        StatusChip(icon: Icons.swap_vert, text: distance),
                      Text(
                        'Last commit $sha, ${agoWords(branch.committedAt, DateTime.now())}',
                        style: detail,
                      ),
                    ],
                  ),
                ],
              ),
            ),
            if (open != null) ...[
              const SizedBox(width: Space.sm),
              Pressable(
                label: 'Open pull request ${open.title}',
                onPressed: () => onOpenPull(open),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(Icons.call_split, size: 15, color: palette.accent),
                    const SizedBox(width: Space.xs),
                    ExcludeSemantics(
                      child: Text(
                        'Pull request ${issueNumber(open.pull)}',
                        style: TextStyle(fontSize: Font.ui, color: palette.accent),
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}
