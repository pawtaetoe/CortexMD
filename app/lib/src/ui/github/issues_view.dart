// The Issues view (docs/04 §3): a mirrored repository's issues as a List or a Board, read
// from this device's mirror, with the open issue beside them. Edits queue and reach GitHub
// on the next refresh. Each part listens only to what it shows (docs/05 §6).
import 'package:flutter/material.dart';

import '../../core/backend.dart';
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
import '../skeleton.dart';
import '../tokens.dart';
import 'issue_detail.dart';
import 'issue_parts.dart';
import 'manage_repo.dart';
import 'new_issue_dialog.dart';

class IssuesView extends StatefulWidget {
  const IssuesView({super.key, required this.workspace, required this.section});

  final Workspace workspace;
  // The section whose repositories it shows: `local` or `space:<slug>`.
  final String section;

  @override
  State<IssuesView> createState() => _IssuesViewState();
}

class _IssuesViewState extends State<IssuesView> {
  late final IssuesState _issues = widget.workspace.issuesOf(widget.section);

  @override
  void initState() {
    super.initState();
    _issues.open();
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
    // Without an admin key Manage stays hidden; with several repositories it asks which.
    final manage = ValueListenableBuilder<bool>(
      valueListenable: widget.workspace.links.canManage,
      builder: (context, canManage, _) => !canManage
          ? const SizedBox.shrink()
          : ListenableBuilder(
              listenable: Listenable.merge([_issues.repo, _issues.repos]),
              builder: (context, _) {
                final choices = [?_issues.repo.value];
                if (choices.isEmpty) choices.addAll(_issues.repos.value);
                return choices.isEmpty
                    ? const SizedBox.shrink()
                    : Padding(
                        padding: const EdgeInsets.only(right: Space.sm),
                        child: Builder(
                          builder: (button) => LabelButton(
                            'Manage repository',
                            onPressed: () => manageRepo(button, widget.workspace, choices),
                          ),
                        ),
                      );
              },
            ),
    );
    final newIssue = LabelButton(
      'New issue',
      tone: ButtonTone.primary,
      onPressed: () => showNewIssue(context, widget.workspace, _issues),
    );
    final listing = IssuesListing(workspace: widget.workspace, issues: _issues);
    return Padding(
      padding: EdgeInsets.fromLTRB(viewSide(context), Space.xl, viewSide(context), 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // A phone puts the repository, Refresh and its admin under the title.
          if (phone) ...[
            Row(
              children: [
                Expanded(child: title),
                newIssue,
              ],
            ),
            const SizedBox(height: Space.sm),
            Wrap(
              spacing: Space.sm,
              runSpacing: Space.sm,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                _RepoButton(issues: _issues),
                _RefreshButton(issues: _issues),
                manage,
              ],
            ),
          ] else
            Row(
              children: [
                title,
                const SizedBox(width: Space.md),
                // Shortens, never pushes the buttons off the row, when names are long.
                Flexible(child: _RepoButton(issues: _issues)),
                const Spacer(),
                manage,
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
                        issues: _issues,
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
    final words = TextStyle(fontSize: Font.body, color: palette.muted);
    return ListenableBuilder(
      listenable: Listenable.merge([issues.repo, issues.repos]),
      builder: (context, _) {
        final repos = issues.repos.value;
        final repo = issues.repo.value;
        if (repos.isEmpty) return const SizedBox.shrink();
        // One repository needs no choosing; two or more get a filter.
        if (repos.length == 1) {
          return Text(repos.single, maxLines: 1, overflow: TextOverflow.ellipsis, style: words);
        }
        return Builder(
          builder: (context) => Pressable(
            label: 'Repository: ${repo ?? 'all'}',
            onPressed: () => showMenuFrom(context, [
              MenuEntry('All repositories', () => issues.chooseRepo(null), checked: repo == null),
              for (final each in repos)
                MenuEntry(each, () => issues.chooseRepo(each), checked: each == repo),
            ]),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: Text(
                    repo ?? 'All repositories',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: words,
                  ),
                ),
                Icon(Icons.expand_more, size: 18, color: palette.muted),
              ],
            ),
          ),
        );
      },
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
          if (mode == IssuesMode.board) _ProjectPicker(issues: issues),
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

// Which project the Board shows, when the section's repositories have more than one.
class _ProjectPicker extends StatelessWidget {
  const _ProjectPicker({required this.issues});

  final IssuesState issues;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([issues.projects, issues.project]),
      builder: (context, _) {
        final projects = issues.projects.value;
        if (projects.length < 2) return const SizedBox.shrink();
        final active = issues.activeProject;
        return Builder(
          builder: (context) => Pressable(
            label: 'Project: ${active?.title}',
            onPressed: () => showMenuFrom(context, [
              for (final each in projects)
                MenuEntry(
                  each.title,
                  () => issues.chooseProject(each.id),
                  checked: each.id == active?.id,
                ),
            ]),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(Icons.view_kanban_outlined, size: 15, color: palette.muted),
                const SizedBox(width: Space.xs),
                Text(
                  active?.title ?? 'Project',
                  style: TextStyle(fontSize: Font.ui, color: palette.text),
                ),
                Icon(Icons.expand_more, size: 18, color: palette.muted),
              ],
            ),
          ),
        );
      },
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
  const IssuesListing({super.key, required this.workspace, required this.issues});

  final Workspace workspace;
  final IssuesState issues;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<IssuesShown>(
      valueListenable: issues.shown,
      builder: (context, shown, _) => AnimatedSwitcher(
        duration: Motion.switchFor(context),
        switchInCurve: Motion.curve,
        switchOutCurve: Motion.curve,
        child: KeyedSubtree(
          key: ValueKey(shown.runtimeType),
          child: switch (shown) {
            IssuesReading() => const Skeleton(label: 'Reading issues'),
            IssuesSetup(:final words, :final inSettings) => _Empty(
              words: words,
              action: inSettings ? 'Open Settings' : null,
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
                  'in ${issues.repo.value ?? (issues.repos.value.length == 1 ? issues.repos.value.single : 'these repositories')}'
                  '${issues.label.value == null ? '' : ' labelled ${issues.label.value}'}.',
              action: 'New issue',
              onAction: () => showNewIssue(context, workspace, issues),
            ),
            IssuesList(issues: final list) => ListView.builder(
              padding: const EdgeInsets.only(bottom: Space.xxl),
              itemCount: list.length,
              itemBuilder: (context, at) => IssueRow(issues: issues, issue: list[at]),
            ),
            IssuesBoard(:final board) => _BoardColumns(
              workspace: workspace,
              issues: issues,
              board: board,
            ),
          },
        ),
      ),
    );
  }
}

// The Board. When the project's Status can change here, cards drag between columns: the
// card moves at once and goes back, saying why, if the move can't be queued. The issue's
// pane keeps its Status menu for the keyboard.
class _BoardColumns extends StatelessWidget {
  const _BoardColumns({required this.workspace, required this.issues, required this.board});

  final Workspace workspace;
  final IssuesState issues;
  final IssueBoard board;

  static const _width = 280.0;

  Future<void> _drop(IssueSummary card, String? to) async {
    final number = issueNumber(card.issue);
    final where = to ?? 'No status';
    try {
      await issues.moveCard(card, to);
      workspace.notices.say('Moving $number to $where. It reaches GitHub the next time it syncs.');
    } on Object catch (error) {
      workspace.notices.error('Couldn’t move $number to $where. ${failureWords(error)}');
    }
  }

  @override
  Widget build(BuildContext context) {
    final movable = issues.movableProject != null;
    return ListView(
      scrollDirection: Axis.horizontal,
      padding: const EdgeInsets.only(bottom: Space.lg),
      children: [
        for (final column in board.columns)
          _BoardColumn(
            key: ValueKey(column.name),
            column: column,
            width: _width,
            onDrop: movable ? (card) => _drop(card, column.name) : null,
            cards: [
              for (final issue in column.issues)
                movable
                    ? _DraggableCard(
                        key: ValueKey(issue.issue),
                        issues: issues,
                        issue: issue,
                        width: _width - 2 * Space.sm,
                      )
                    : IssueCard(key: ValueKey(issue.issue), issues: issues, issue: issue),
            ],
          ),
      ],
    );
  }
}

// A column that takes a dragged card from another column, tinted while one is over it.
class _BoardColumn extends StatelessWidget {
  const _BoardColumn({
    super.key,
    required this.column,
    required this.width,
    required this.cards,
    required this.onDrop,
  });

  final IssueColumn column;
  final double width;
  final List<Widget> cards;
  final ValueChanged<IssueSummary>? onDrop;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    // Built once, so hovering a card over the column repaints its tint alone.
    final content = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(Space.xs, Space.xs, Space.xs, Space.sm),
          child: Semantics(
            header: true,
            child: Text(
              '${column.name ?? 'No status'}  ${column.issues.length}',
              style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text),
            ),
          ),
        ),
        Expanded(child: ListView(children: cards)),
      ],
    );
    Widget box({required bool hovered}) => AnimatedContainer(
      duration: Motion.reduced(context) ? Duration.zero : Motion.colour,
      curve: Motion.curve,
      width: width,
      margin: const EdgeInsets.only(right: Space.md),
      padding: const EdgeInsets.all(Space.sm),
      decoration: BoxDecoration(
        color: hovered
            ? Color.alphaBlend(palette.accent.withAlpha(28), palette.codeFill)
            : palette.codeFill,
        borderRadius: BorderRadius.circular(Space.radius + 2),
        border: Border.all(color: hovered ? palette.accent : Colors.transparent),
      ),
      child: content,
    );
    final drop = onDrop;
    if (drop == null) return box(hovered: false);
    return DragTarget<IssueSummary>(
      onWillAcceptWithDetails: (details) =>
          !column.issues.any((each) => each.issue == details.data.issue),
      onAcceptWithDetails: (details) => drop(details.data),
      builder: (context, candidates, _) => box(hovered: candidates.isNotEmpty),
    );
  }
}

// A Board card that drags to another column; it stays dimmed in place while it moves.
class _DraggableCard extends StatelessWidget {
  const _DraggableCard({super.key, required this.issues, required this.issue, required this.width});

  final IssuesState issues;
  final IssueSummary issue;
  final double width;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final card = IssueCard(issues: issues, issue: issue);
    return Draggable<IssueSummary>(
      data: issue,
      feedback: Material(
        type: MaterialType.transparency,
        child: Container(
          width: width,
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(Space.radius),
            boxShadow: [
              BoxShadow(color: palette.backdrop, blurRadius: 12, offset: const Offset(0, 4)),
            ],
          ),
          child: card,
        ),
      ),
      childWhenDragging: Opacity(opacity: 0.4, child: card),
      child: card,
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty({required this.words, required this.action, required this.onAction});

  final String words;
  final String? action;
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
          if (action != null) ...[
            const SizedBox(height: Space.lg),
            LabelButton(action!, onPressed: onAction),
          ],
        ],
      ),
    );
  }
}
