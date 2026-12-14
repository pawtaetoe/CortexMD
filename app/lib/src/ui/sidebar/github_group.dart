// A section's GitHub group (docs/04; space-repos plan): under Local or a space that links
// repositories, a fold holding Issues, Board, Pull requests, Branches, CI runs and Manage for
// those repositories, over the
// section's notes. Sections that link none show nothing. The rows aren't folders and never
// join the note tree. Only the group rebuilds when links, the token or the admin key change,
// and a space's list firing again with the same links changes nothing.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../state/issues_state.dart';
import '../../state/sidebar_state.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../github/manage_repo.dart';
import '../motion.dart';
import '../pressable.dart';
import '../selector.dart';
import '../tokens.dart';
import 'foot_row.dart';
import 'tree_row.dart';

const tokenlessLine = 'Add a GitHub token in Settings → Advanced to bring in issues.';

class GitHubGroup extends StatefulWidget {
  const GitHubGroup({
    super.key,
    required this.workspace,
    required this.section,
    required this.touch,
  });

  final Workspace workspace;
  final Section section;
  final bool touch;

  @override
  State<GitHubGroup> createState() => _GitHubGroupState();
}

class _GitHubGroupState extends State<GitHubGroup> {
  late List<String> _repos = _linked;
  late bool _tokenless = widget.workspace.links.tokenless.value;
  late bool _canManage = widget.workspace.links.canManage.value;

  List<String> get _linked => widget.workspace.links.of(widget.section.id);

  @override
  void initState() {
    super.initState();
    widget.workspace.links.changes.addListener(_changed);
  }

  @override
  void dispose() {
    widget.workspace.links.changes.removeListener(_changed);
    super.dispose();
  }

  // The spaces list fires on every tree read, so this only rebuilds for what the group shows.
  void _changed() {
    final links = widget.workspace.links;
    if (listEquals(_repos, _linked) &&
        _tokenless == links.tokenless.value &&
        _canManage == links.canManage.value) {
      return;
    }
    setState(() {
      _repos = _linked;
      _tokenless = links.tokenless.value;
      _canManage = links.canManage.value;
    });
  }

  @override
  Widget build(BuildContext context) {
    if (_repos.isEmpty) return const SliverToBoxAdapter();
    final section = widget.section.id;
    return ValueListenableBuilder<bool>(
      valueListenable: widget.workspace.sidebar.foldedOf(section),
      // The section folded takes its group with it.
      builder: (context, folded, _) => SliverToBoxAdapter(
        child: folded
            ? const SizedBox.shrink()
            : _Group(
                workspace: widget.workspace,
                section: section,
                repos: _repos,
                tokenless: _tokenless,
                canManage: _canManage,
                touch: widget.touch,
              ),
      ),
    );
  }
}

class _Group extends StatelessWidget {
  const _Group({
    required this.workspace,
    required this.section,
    required this.repos,
    required this.tokenless,
    required this.canManage,
    required this.touch,
  });

  final Workspace workspace;
  final String section;
  final List<String> repos;
  final bool tokenless;
  final bool canManage;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final extent = rowExtentOf(context, touch: touch);
    final current = workspace.tabs.current;
    final issues = workspace.issuesOf(section);
    final rows = tokenless
        ? Padding(
            padding: const EdgeInsets.fromLTRB(Space.md, Space.xs, Space.sm, Space.sm),
            child: Text(
              tokenlessLine,
              style: TextStyle(fontSize: Font.small, height: 1.4, color: palette.muted),
            ),
          )
        : Padding(
            padding: const EdgeInsets.only(left: Space.md),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                SizedBox(
                  height: extent,
                  child: _IssuesRow(
                    workspace: workspace,
                    issues: issues,
                    current: current,
                    mode: IssuesMode.list,
                  ),
                ),
                SizedBox(
                  height: extent,
                  child: _IssuesRow(
                    workspace: workspace,
                    issues: issues,
                    current: current,
                    mode: IssuesMode.board,
                  ),
                ),
                SizedBox(
                  height: extent,
                  child: _ViewRow(
                    current: current,
                    icon: Icons.call_split,
                    label: 'Pull requests',
                    here: (target) => target is PullsTarget && target.section == section,
                    onPressed: () => workspace.openPulls(section),
                  ),
                ),
                SizedBox(
                  height: extent,
                  child: _ViewRow(
                    current: current,
                    icon: Icons.account_tree_outlined,
                    label: 'Branches',
                    here: (target) => target is BranchesTarget && target.section == section,
                    onPressed: () => workspace.openBranches(section),
                  ),
                ),
                SizedBox(
                  height: extent,
                  child: _ViewRow(
                    current: current,
                    icon: Icons.play_circle_outline,
                    label: 'CI runs',
                    here: (target) => target is RunsTarget && target.section == section,
                    onPressed: () => workspace.openRuns(section),
                  ),
                ),
                if (canManage)
                  SizedBox(
                    height: extent,
                    child: Builder(
                      builder: (button) => ValueSelector<TabTarget, bool>(
                        listenable: current,
                        select: (target) => target is AdminTarget && repos.contains(target.repo),
                        builder: (context, open, _) => FootRow(
                          icon: Icons.admin_panel_settings_outlined,
                          label: 'Manage',
                          open: open,
                          onPressed: () => manageRepo(button, workspace, repos),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          );
    return Semantics(
      container: true,
      explicitChildNodes: true,
      child: ValueListenableBuilder<bool>(
        valueListenable: workspace.sidebar.githubFoldedOf(section),
        builder: (context, folded, _) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SizedBox(
              height: extent,
              child: Semantics(
                expanded: !folded,
                child: Pressable(
                  onPressed: () => workspace.sidebar.toggleGitHub(section),
                  padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.xs),
                  child: Row(
                    children: [
                      AnimatedRotation(
                        turns: folded ? 0 : 0.25,
                        duration: Motion.colourFor(context),
                        curve: Motion.curve,
                        child: Icon(Icons.chevron_right, size: 14, color: palette.faint),
                      ),
                      const SizedBox(width: Space.xs),
                      Text(
                        'GitHub',
                        style: TextStyle(
                          fontSize: Font.small,
                          fontWeight: FontWeight.w600,
                          color: palette.muted,
                        ),
                      ),
                      const SizedBox(width: Space.sm),
                      Expanded(
                        child: Text(
                          repos.join(', '),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(fontSize: Font.small, color: palette.faint),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
            Reveal(open: !folded, child: rows),
          ],
        ),
      ),
    );
  }
}

// A view of the section: marked while the tab shows it.
class _ViewRow extends StatelessWidget {
  const _ViewRow({
    required this.current,
    required this.icon,
    required this.label,
    required this.here,
    required this.onPressed,
  });

  final ValueListenable<TabTarget> current;
  final IconData icon;
  final String label;
  // Whether a tab showing `target` is this row's view of this section.
  final bool Function(TabTarget target) here;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => ValueSelector<TabTarget, bool>(
    listenable: current,
    select: here,
    builder: (context, open, _) =>
        FootRow(icon: icon, label: label, open: open, onPressed: onPressed),
  );
}

// Issues or the Board of the section: marked while its tab shows that mode.
class _IssuesRow extends StatelessWidget {
  const _IssuesRow({
    required this.workspace,
    required this.issues,
    required this.current,
    required this.mode,
  });

  final Workspace workspace;
  final IssuesState issues;
  final ValueListenable<TabTarget> current;
  final IssuesMode mode;

  @override
  Widget build(BuildContext context) {
    final board = mode == IssuesMode.board;
    Widget row({required bool open}) => FootRow(
      icon: board ? Icons.view_kanban_outlined : Icons.adjust,
      label: board ? 'Board' : 'Issues',
      open: open,
      onPressed: () => workspace.openIssues(issues.section, board),
    );
    // Only the row of the tab that shows this section listens to the mode.
    return ValueSelector<TabTarget, bool>(
      listenable: current,
      select: (target) => target is IssuesTarget && target.section == issues.section,
      builder: (context, here, _) => !here
          ? row(open: false)
          : ValueListenableBuilder<IssuesMode>(
              valueListenable: issues.mode,
              builder: (context, shown, _) => row(open: shown == mode),
            ),
    );
  }
}
