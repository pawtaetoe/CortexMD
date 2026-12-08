// An issue as the List and the Board show it: its state, number and title, label pills,
// assignees, and a mark while edits wait to send. Selecting one opens it beside the listing;
// only the rows whose selection changed redraw.
import 'package:flutter/material.dart';

import '../../core/github_calls.dart';
import '../../rust/api/github.dart';
import '../../state/issues_state.dart';
import '../pressable.dart';
import '../selector.dart';
import '../tokens.dart';

class IssueRow extends StatelessWidget {
  const IssueRow({super.key, required this.issues, required this.issue});

  final IssuesState issues;
  final IssueSummary issue;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueSelector<String?, bool>(
      listenable: issues.selected,
      select: (selected) => selected == issue.issue,
      builder: (context, selected, _) => Pressable(
        selected: selected,
        fill: selected ? palette.selected : null,
        onPressed: () => issues.selected.value = selected ? null : issue.issue,
        padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 9),
        child: Row(
          children: [
            IssueStateIcon(state: issue.state),
            const SizedBox(width: Space.sm),
            SizedBox(
              width: 52,
              child: Text(
                issueNumber(issue.issue),
                style: TextStyle(fontSize: Font.ui, color: palette.muted),
              ),
            ),
            Expanded(
              child: Text(
                issue.title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui + 1, color: palette.text),
              ),
            ),
            for (final label in issue.labels.take(3)) ...[
              const SizedBox(width: Space.xs),
              LabelPill(label),
            ],
            if (issue.assignees.isNotEmpty) ...[
              const SizedBox(width: Space.sm),
              Text(
                issue.assignees.join(', '),
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
            ],
            if (issue.pending) ...[const SizedBox(width: Space.sm), const PendingMark()],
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
        child: Pressable(
          selected: selected,
          fill: palette.raised,
          hoverFill: palette.raised,
          radius: Space.radius,
          onPressed: () => issues.selected.value = selected ? null : issue.issue,
          padding: EdgeInsets.zero,
          child: Container(
            padding: const EdgeInsets.all(Space.md),
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(Space.radius),
              border: Border.all(color: selected ? palette.accent : palette.border),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    IssueStateIcon(state: issue.state),
                    const SizedBox(width: Space.xs),
                    Text(
                      issueNumber(issue.issue),
                      style: TextStyle(fontSize: Font.small, color: palette.muted),
                    ),
                    const Spacer(),
                    if (issue.pending) const PendingMark(),
                  ],
                ),
                const SizedBox(height: Space.xs),
                Text(
                  issue.title,
                  maxLines: 3,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: Font.ui, height: 1.4, color: palette.text),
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
        open ? Icons.radio_button_checked : Icons.check_circle_outline,
        size: 16,
        color: open ? palette.ok : palette.muted,
      ),
    );
  }
}

// A label as a soft pill with dark text.
class LabelPill extends StatelessWidget {
  const LabelPill(this.label, {super.key});

  final String label;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
      decoration: BoxDecoration(
        color: palette.codeFill,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: palette.border),
      ),
      child: Text(
        label,
        style: TextStyle(fontSize: Font.small - 1, color: palette.text),
      ),
    );
  }
}

// Edits to this issue wait to send to GitHub.
class PendingMark extends StatelessWidget {
  const PendingMark({super.key});

  @override
  Widget build(BuildContext context) => Tooltip(
    message: 'Waiting to send to GitHub',
    child: Icon(
      Icons.cloud_upload_outlined,
      size: 15,
      color: Palette.of(context).muted,
      semanticLabel: 'Waiting to send to GitHub',
    ),
  );
}
