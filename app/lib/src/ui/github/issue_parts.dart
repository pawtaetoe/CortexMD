// An issue as the List and the Board show it: its state, number and title, label pills,
// assignees, and a mark while edits wait to send. Selecting one opens it beside the listing;
// only the rows whose selection changed redraw.
import 'package:flutter/material.dart';

import '../../core/github_calls.dart';
import '../../rust/api/github.dart';
import '../../state/issues_state.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/card_look.dart';
import '../kit/chosen_row.dart';
import '../kit/buttons.dart';
import '../layout.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';
import 'lock_parts.dart';

// What a row or card says to a screen reader in place of the number, title and state it shows.
String _announced(IssueSummary issue) =>
    '${issueNumber(issue.issue)}, ${issue.title}, ${issue.state}';

// Labels a row shows before "+N".
const _rowLabels = 3;

class IssueRow extends StatelessWidget {
  const IssueRow({super.key, required this.issues, required this.issue});

  final IssuesState issues;
  final IssueSummary issue;

  // The number column's width in ems of the row's text, so it grows with the text size.
  static const _numberEms = 3.7;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final numberWidth = ems(context, _numberEms);
    final more = issue.labels.length - _rowLabels;
    final facts = [
      if (issue.labels.isNotEmpty)
        Wrap(
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: Space.xs,
          runSpacing: Space.xs,
          children: [
            for (final label in issue.labels.take(_rowLabels)) LabelPill(label),
            if (more > 0)
              Text(
                '+$more',
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
          ],
        ),
      if (issue.assignees.isNotEmpty)
        Text(
          issue.assignees.join(', '),
          style: TextStyle(fontSize: Font.small, color: palette.muted),
        ),
      if (issue.pending) const PendingMark(),
    ];
    return ValueSelector<String?, bool>(
      listenable: issues.selected,
      select: (selected) => selected == issue.issue,
      builder: (context, selected, _) => Pressable(
        label: _announced(issue),
        selected: selected,
        fill: selected ? palette.selected : null,
        onPressed: () => issues.selected.value = selected ? null : issue.issue,
        padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.snug),
        child: Row(
          children: [
            ExcludeSemantics(child: IssueStateIcon(state: issue.state)),
            const SizedBox(width: Space.sm),
            ExcludeSemantics(
              child: SizedBox(
                width: numberWidth,
                child: Text(
                  issueNumber(issue.issue),
                  maxLines: 1,
                  style: TextStyle(fontSize: Font.ui, color: palette.muted),
                ),
              ),
            ),
            // The labels and people go under the title where they don't fit beside it.
            Expanded(
              child: Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: Space.sm,
                runSpacing: Space.xs,
                children: [
                  ExcludeSemantics(child: RowTitle(issue.title)),
                  if (facts.isNotEmpty)
                    Wrap(
                      crossAxisAlignment: WrapCrossAlignment.center,
                      spacing: Space.sm,
                      runSpacing: Space.xs,
                      children: facts,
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

class IssueCard extends StatelessWidget {
  const IssueCard({super.key, required this.issues, required this.issue});

  final IssuesState issues;
  final IssueSummary issue;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueSelector<String?, bool>(
      listenable: issues.selected,
      select: (selected) => selected == issue.issue,
      builder: (context, selected, _) => Padding(
        padding: const EdgeInsets.only(bottom: Space.sm),
        child: DecoratedBox(
          decoration: cardLook(palette, fill: palette.lifted),
          // The bar tells the open card apart where its fill is the others' too, in dark.
          child: ChosenBar(
            chosen: selected,
            child: Pressable(
              label: _announced(issue),
              selected: selected,
              radius: Space.radiusCard,
              onPressed: () => issues.selected.value = selected ? null : issue.issue,
              padding: const EdgeInsets.all(Space.md),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      ExcludeSemantics(child: IssueStateIcon(state: issue.state)),
                      const SizedBox(width: Space.xs),
                      ExcludeSemantics(
                        child: Text(
                          issueNumber(issue.issue),
                          style: TextStyle(fontSize: Font.small, color: palette.muted),
                        ),
                      ),
                      const Spacer(),
                      if (issue.pending) const PendingMark(),
                    ],
                  ),
                  const SizedBox(height: Space.xs),
                  ExcludeSemantics(
                    child: Text(
                      issue.title,
                      maxLines: 3,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(fontSize: Font.ui, height: 1.4, color: palette.text),
                    ),
                  ),
                  if (issue.labels.isNotEmpty) ...[
                    const SizedBox(height: Space.sm),
                    Wrap(
                      spacing: Space.xs,
                      runSpacing: Space.xs,
                      children: [for (final label in issue.labels) LabelPill(label)],
                    ),
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

// Open in green with a dot, closed in muted with a tick: shape and colour both say it.
class IssueStateIcon extends StatelessWidget {
  const IssueStateIcon({super.key, required this.state});

  final String state;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final open = state == 'open';
    return Semantics(
      label: open ? 'Open' : 'Closed',
      child: Icon(
        open ? AppIcons.issueOpen : AppIcons.issueClosed,
        size: 16,
        color: open ? palette.ok : palette.muted,
      ),
    );
  }
}

// A row's title on one line, or on two where one would show only a few letters.
class RowTitle extends StatelessWidget {
  const RowTitle(this.words, {super.key, this.weight = FontWeight.w400});

  final String words;
  final FontWeight weight;

  // The narrowest line, in ems of its text, that shows enough of a title by itself.
  static const _leastEms = 12.0;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) => Text(
      words,
      maxLines: box.maxWidth < ems(context, _leastEms) ? 2 : 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(fontSize: Font.ui + 1, fontWeight: weight, color: Palette.of(context).text),
    ),
  );
}

// A label as a soft pill with dark text.
class LabelPill extends StatelessWidget {
  const LabelPill(this.label, {super.key});

  final String label;

  // The widest a pill grows, in ems of its text, so a long label is cut in a row.
  static const _maxEms = 12;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final maxWidth = MediaQuery.textScalerOf(context).scale(Font.small) * _maxEms;
    return ConstrainedBox(
      constraints: BoxConstraints(maxWidth: maxWidth),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: Space.tight, vertical: Space.xxs),
        decoration: BoxDecoration(
          color: palette.chip,
          borderRadius: BorderRadius.circular(Space.radiusMark),
        ),
        child: Text(
          label,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(fontSize: Font.small, color: palette.text),
        ),
      ),
    );
  }
}

// One comment on an issue or pull request, marked while it waits to send.
class CommentTile extends StatelessWidget {
  const CommentTile(this.comment, {super.key});

  final IssueComment comment;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      margin: const EdgeInsets.only(bottom: Space.sm),
      padding: const EdgeInsets.all(Space.md),
      decoration: BoxDecoration(
        color: palette.codeFill,
        borderRadius: BorderRadius.circular(Space.radius),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            '${comment.author ?? 'Someone'}${comment.pending ? ', waiting to send' : ''}',
            style: TextStyle(
              fontSize: Font.small,
              fontWeight: FontWeight.w600,
              color: palette.muted,
            ),
          ),
          const SizedBox(height: Space.xs),
          SelectableText(
            comment.body,
            style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text),
          ),
        ],
      ),
    );
  }
}

// The box to write a comment in, and the button that queues it; the button is off, and Enter
// sends nothing, while `repo` is read only.
class CommentComposer extends StatelessWidget {
  const CommentComposer({
    super.key,
    required this.workspace,
    required this.repo,
    required this.controller,
    required this.busy,
    required this.onSend,
  });

  final Workspace workspace;
  final String repo;
  final TextEditingController controller;
  final bool busy;
  final VoidCallback onSend;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      SettingsField(
        controller: controller,
        label: 'Comment',
        hint: 'Write a comment',
        onSubmitted: (_) {
          if (workspace.repoLocks.editable(repo)) onSend();
        },
      ),
      const SizedBox(height: Space.sm),
      Align(
        alignment: Alignment.centerLeft,
        child: LockedButton(
          'Comment',
          workspace: workspace,
          repo: repo,
          tone: ButtonTone.primary,
          busy: busy,
          onPressed: onSend,
        ),
      ),
    ],
  );
}

// Edits to this issue wait to send to GitHub.
class PendingMark extends StatelessWidget {
  const PendingMark({super.key});

  @override
  Widget build(BuildContext context) => Tooltip(
    message: 'Waiting to send to GitHub',
    child: Icon(
      AppIcons.pendingUpload,
      size: 15,
      color: Palette.of(context).muted,
      semanticLabel: 'Waiting to send to GitHub',
    ),
  );
}
