// The Issues view (docs/04 §3): a mirrored repository's issues as a List or a Board, read
// from this device's mirror, with the open issue beside them. Edits queue and reach GitHub
// on the next refresh. Each part listens only to what it shows (docs/05 §6).
import 'package:flutter/material.dart';

import '../../core/github_calls.dart';
import '../../rust/api/github.dart';
import '../../state/issues_state.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../choice_strip.dart';
import '../layout.dart';
import '../motion.dart';
import '../popup.dart';
import '../pressable.dart';
import '../tokens.dart';
import 'issue_detail.dart';
import 'issue_parts.dart';
import 'new_issue_dialog.dart';

class IssuesView extends StatefulWidget {
  const IssuesView({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<IssuesView> createState() => _IssuesViewState();
}

class _IssuesViewState extends State<IssuesView> {
  // Whether an admin token is set, for Manage repository.
  var _canManage = false;

  IssuesState get _issues => widget.workspace.issues;

  @override
  void initState() {
    super.initState();
    _issues.open();
    _readAdmin();
  }

  Future<void> _readAdmin() async {
    try {
      final admin = await widget.workspace.backend.repoAdmin.settings();
      if (mounted && admin.token != 'none') setState(() => _canManage = true);
    } on Object {
      // Without the admin settings, Manage repository stays hidden.
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final phone = isPhone(context);
    final title = Semantics(
      header: true,
      child: Text(
        'Issues',
        style: TextStyle(
          fontSize: Font.title - 6,
          fontWeight: FontWeight.w600,
          letterSpacing: -0.5,
          color: palette.text,
        ),
      ),
    );
    final manage = _canManage
        ? ValueListenableBuilder<String?>(
            valueListenable: _issues.repo,
            builder: (context, repo, _) => repo == null
                ? const SizedBox.shrink()
                : LabelButton(
                    'Manage repository',
                    onPressed: () => widget.workspace.openAdmin(repo),
                  ),
          )
        : null;
    final newIssue = LabelButton(
      'New issue',
      tone: ButtonTone.primary,
      onPressed: () => showNewIssue(context, widget.workspace),
    );
    final listing = IssuesListing(workspace: widget.workspace);
    return Padding(
      padding: EdgeInsets.fromLTRB(viewSide(context), Space.xl, viewSide(context), 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // A phone puts the repository, Refresh and its admin under the title.
          if (phone) ...[
            Row(children: [title, const Spacer(), newIssue]),
            const SizedBox(height: Space.sm),
            Wrap(
              spacing: Space.sm,
              runSpacing: Space.sm,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                _RepoButton(issues: _issues),
                _RefreshButton(issues: _issues),
                ?manage,
              ],
            ),
          ] else
            Row(
              children: [
                title,
                const SizedBox(width: Space.md),
                _RepoButton(issues: _issues),
                const Spacer(),
                if (manage != null)
                  Padding(
                    padding: const EdgeInsets.only(right: Space.sm),
                    child: manage,
                  ),
                _RefreshButton(issues: _issues),
                const SizedBox(width: Space.sm),
                newIssue,
              ],
            ),
          const SizedBox(height: Space.md),
          _Filters(issues: _issues),
          _StatusLine(issues: _issues),
          const SizedBox(height: Space.sm),
          Expanded(
            child: ValueListenableBuilder<String?>(
              valueListenable: _issues.selected,
              child: listing,
              builder: (context, selected, listing) {
                final detail = selected == null
                    ? null
                    : IssueDetailPane(
                        key: ValueKey(selected),
                        workspace: widget.workspace,
                        issue: selected,
                      );
                // A phone shows the open issue in the listing's place.
                if (phone) {
                  return AnimatedSwitcher(
                    duration: Motion.switchFor(context),
                    child: detail ?? listing!,
                  );
                }
                return Row(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Expanded(child: listing!),
                    AnimatedSwitcher(
                      duration: Motion.switchFor(context),
                      switchInCurve: Motion.curve,
                      switchOutCurve: Motion.curve,
                      child: detail ?? const SizedBox.shrink(),
                    ),
                  ],
                );
              },
            ),
          ),
        ],
      ),
    );
  }
}

class _RepoButton extends StatelessWidget {
  const _RepoButton({required this.issues});

  final IssuesState issues;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<String?>(
      valueListenable: issues.repo,
      builder: (context, repo, _) => repo == null
          ? const SizedBox.shrink()
          : Builder(
              builder: (context) => Pressable(
                label: 'Repository: $repo',
                onPressed: issues.repos.value.length < 2
                    ? null
                    : () => showMenuFrom(context, [
                        for (final each in issues.repos.value)
                          MenuEntry(each, () => issues.chooseRepo(each), checked: each == repo),
                      ]),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      repo,
                      style: TextStyle(fontSize: Font.body, color: palette.muted),
                    ),
                    if (issues.repos.value.length > 1)
                      Icon(Icons.expand_more, size: 18, color: palette.muted),
                  ],
                ),
              ),
            ),
    );
  }
}

class _RefreshButton extends StatefulWidget {
  const _RefreshButton({required this.issues});

  final IssuesState issues;

  @override
  State<_RefreshButton> createState() => _RefreshButtonState();
}

class _RefreshButtonState extends State<_RefreshButton> {
  var _busy = false;

  Future<void> _refresh() async {
    setState(() => _busy = true);
    await widget.issues.refresh();
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) => LabelButton('Refresh', busy: _busy, onPressed: _refresh);
}

class _Filters extends StatelessWidget {
  const _Filters({required this.issues});

  final IssuesState issues;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<IssuesMode>(
      valueListenable: issues.mode,
      // Wraps to a second line on a phone.
      builder: (context, mode, _) => Wrap(
        spacing: Space.md,
        runSpacing: Space.sm,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          ChoiceStrip<IssuesMode>(
            label: 'Show as',
            values: IssuesMode.values,
            nameOf: (each) => each == IssuesMode.list ? 'List' : 'Board',
            chosen: mode,
            onChosen: issues.showMode,
          ),
          if (mode == IssuesMode.list) ...[
            ValueListenableBuilder<String>(
              valueListenable: issues.state,
              builder: (context, state, _) => ChoiceStrip<String>(
                label: 'Which issues',
                values: const ['open', 'closed', 'all'],
                nameOf: (each) => switch (each) {
                  'open' => 'Open',
                  'closed' => 'Closed',
                  _ => 'All',
                },
                chosen: state,
                onChosen: issues.showState,
              ),
            ),
            ValueListenableBuilder<String?>(
              valueListenable: issues.label,
              builder: (context, label, _) => Builder(
                builder: (context) => Pressable(
                  label: label == null ? 'Filter by label' : 'Label: $label',
                  onPressed: () => showMenuFrom(context, [
                    MenuEntry('Any label', () => issues.showLabel(null), checked: label == null),
                    for (final each in issues.labels)
                      MenuEntry(each, () => issues.showLabel(each), checked: each == label),
                  ]),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Icon(Icons.sell_outlined, size: 15, color: palette.muted),
                      const SizedBox(width: Space.xs),
                      Text(
                        label ?? 'Any label',
                        style: TextStyle(fontSize: Font.ui, color: palette.text),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ],
        ],
      ),
    );
  }
}

// The last refresh, or why it couldn't bring everything in.
class _StatusLine extends StatelessWidget {
  const _StatusLine({required this.issues});

  final IssuesState issues;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<GitHubStatus?>(
      valueListenable: issues.status,
      builder: (context, status, _) {
        final problem = problemWords(status?.problem);
        final last = status?.lastRefreshed;
        final words =
            problem ??
            (status?.refreshing == true
                ? 'Refreshing from GitHub…'
                : last == null
                ? null
                : 'Refreshed ${TimeOfDay.fromDateTime(DateTime.fromMillisecondsSinceEpoch(last * 1000)).format(context)}');
        if (words == null) return const SizedBox(height: Space.sm);
        return Padding(
          padding: const EdgeInsets.only(top: Space.sm),
          child: Semantics(
            liveRegion: problem != null,
            child: Row(
              children: [
                Icon(
                  problem != null ? Icons.warning_amber_rounded : Icons.sync,
                  size: 15,
                  color: problem != null ? Hue.amber600 : palette.faint,
                ),
                const SizedBox(width: Space.xs),
                Expanded(
                  child: Text(
                    words,
                    style: TextStyle(
                      fontSize: Font.small,
                      color: problem != null ? palette.text : palette.muted,
                    ),
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}

// The List or the Board, or why neither shows.
class IssuesListing extends StatelessWidget {
  const IssuesListing({super.key, required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) {
    final issues = workspace.issues;
    return ValueListenableBuilder<IssuesShown>(
      valueListenable: issues.shown,
      builder: (context, shown, _) => AnimatedSwitcher(
        duration: Motion.switchFor(context),
        switchInCurve: Motion.curve,
        switchOutCurve: Motion.curve,
        child: KeyedSubtree(
          key: ValueKey(shown.runtimeType),
          child: switch (shown) {
            IssuesReading() => const _Skeleton(),
            IssuesSetup(:final words) => _Empty(
              words: words,
              action: 'Open Settings',
              onAction: workspace.openSettings,
            ),
            IssuesFailed(:final words) => _Empty(
              words: words,
              action: 'Try again',
              onAction: issues.reload,
            ),
            IssuesList(issues: final list) when list.isEmpty => _Empty(
              words:
                  'No ${issues.state.value == 'all' ? '' : '${issues.state.value} '}issues '
                  'in ${issues.repo.value}${issues.label.value == null ? '' : ' labelled ${issues.label.value}'}.',
              action: 'New issue',
              onAction: () => showNewIssue(context, workspace),
            ),
            IssuesList(issues: final list) => ListView.builder(
              padding: const EdgeInsets.only(bottom: Space.xxl),
              itemCount: list.length,
              itemBuilder: (context, at) => IssueRow(issues: issues, issue: list[at]),
            ),
            IssuesBoard(:final board) => _BoardColumns(issues: issues, board: board),
          },
        ),
      ),
    );
  }
}

class _BoardColumns extends StatelessWidget {
  const _BoardColumns({required this.issues, required this.board});

  final IssuesState issues;
  final IssueBoard board;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ListView(
      scrollDirection: Axis.horizontal,
      padding: const EdgeInsets.only(bottom: Space.lg),
      children: [
        for (final column in board.columns)
          Container(
            width: 280,
            margin: const EdgeInsets.only(right: Space.md),
            padding: const EdgeInsets.all(Space.sm),
            decoration: BoxDecoration(
              color: palette.codeFill,
              borderRadius: BorderRadius.circular(Space.radius + 2),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(Space.xs, Space.xs, Space.xs, Space.sm),
                  child: Semantics(
                    header: true,
                    child: Text(
                      '${column.name ?? 'No status'}  ${column.issues.length}',
                      style: TextStyle(
                        fontSize: Font.ui,
                        fontWeight: FontWeight.w600,
                        color: palette.text,
                      ),
                    ),
                  ),
                ),
                Expanded(
                  child: ListView(
                    children: [
                      for (final issue in column.issues) IssueCard(issues: issues, issue: issue),
                    ],
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }
}

// Grey bars where the listing will be, while it is read.
class _Skeleton extends StatelessWidget {
  const _Skeleton();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: 'Reading issues',
      child: Column(
        children: [
          for (var at = 0; at < 6; at++)
            Container(
              height: 18,
              margin: const EdgeInsets.symmetric(vertical: 11),
              decoration: BoxDecoration(
                color: palette.codeFill,
                borderRadius: BorderRadius.circular(Space.radiusSm),
              ),
            ),
        ],
      ),
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty({required this.words, required this.action, required this.onAction});

  final String words;
  final String action;
  final VoidCallback onAction;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Align(
      alignment: const Alignment(0, -0.5),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(Icons.adjust, size: 28, color: palette.faint),
          const SizedBox(height: Space.md),
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: Text(
              words,
              textAlign: TextAlign.center,
              style: TextStyle(fontSize: Font.body, height: 1.5, color: palette.muted),
            ),
          ),
          const SizedBox(height: Space.lg),
          LabelButton(action, onPressed: onAction),
        ],
      ),
    );
  }
}
