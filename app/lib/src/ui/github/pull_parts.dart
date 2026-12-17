// A pull request as the list shows it: its state, number and title, then draft, review and
// checks as small pills, the repository when the section has several, who and how long ago.
// Selecting one opens it beside the list; only the rows whose selection changed redraw.
import 'package:flutter/material.dart';

import '../../core/github_calls.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/pulls_state.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../kit/tokens.dart';
import 'github_words.dart';
import 'issue_parts.dart';
import 'status_chip.dart';

// What a row says to a screen reader in place of the number, title and state it shows.
String _announced(PullSummary pull) =>
    '${issueNumber(pull.pull)}, ${pull.title}, ${pull.draft ? 'draft, ' : ''}${pull.state}';

class PullRow extends StatelessWidget {
  const PullRow({super.key, required this.pulls, required this.pull, required this.showRepo});

  final PullsState pulls;
  final PullSummary pull;
  // Whether the section has several repositories, so each row names its own.
  final bool showRepo;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final detail = TextStyle(fontSize: Font.small, color: palette.muted);
    return ValueSelector<String?, bool>(
      listenable: pulls.selected,
      select: (selected) => selected == pull.pull,
      builder: (context, selected, _) => Pressable(
        label: _announced(pull),
        selected: selected,
        fill: selected ? palette.selected : null,
        onPressed: () => pulls.selected.value = selected ? null : pull.pull,
        padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.snug),
        child: ExcludeSemantics(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  PullStateIcon(state: pull.state),
                  const SizedBox(width: Space.sm),
                  Text(
                    issueNumber(pull.pull),
                    maxLines: 1,
                    style: TextStyle(fontSize: Font.ui, color: palette.muted),
                  ),
                  const SizedBox(width: Space.sm),
                  Expanded(
                    child: Text(
                      pull.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(fontSize: Font.ui + 1, color: palette.text),
                    ),
                  ),
                  if (pull.pending) ...[const SizedBox(width: Space.sm), const PendingMark()],
                ],
              ),
              const SizedBox(height: Space.xs),
              Wrap(
                spacing: Space.xs,
                runSpacing: Space.xs,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  ...pullChips(pull),
                  if (showRepo) LabelPill(issueRepo(pull.pull)),
                  Text(
                    [
                      ?pull.author,
                      '${pull.head} into ${pull.base}',
                      agoWords(pull.updatedAt, DateTime.now().toUtc()),
                    ].join(' · '),
                    style: detail,
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}

// Draft, review and checks as pills, each with an icon and words as well as its colour.
List<Widget> pullChips(PullSummary pull) => [
  if (pull.draft) const StatusChip(icon: Icons.edit_outlined, text: 'Draft'),
  if (pull.review case final review?)
    switch (review) {
      'approved' => const StatusChip(icon: Icons.check, text: 'Approved', tone: ChipTone.good),
      'changes_requested' => const StatusChip(
        icon: Icons.error_outline,
        text: 'Changes requested',
        tone: ChipTone.bad,
      ),
      _ => const StatusChip(
        icon: Icons.hourglass_empty,
        text: 'Review needed',
        tone: ChipTone.waiting,
      ),
    },
  if (pull.checks case final checks?)
    switch (checks) {
      'success' => const StatusChip(
        icon: Icons.check_circle_outline,
        text: 'Checks passed',
        tone: ChipTone.good,
      ),
      'failure' => const StatusChip(
        icon: Icons.cancel_outlined,
        text: 'Checks failed',
        tone: ChipTone.bad,
      ),
      _ => const StatusChip(
        icon: Icons.hourglass_empty,
        text: 'Checks running',
        tone: ChipTone.waiting,
      ),
    },
];

// Open in green, merged in the accent, closed muted: the shape says it as well.
class PullStateIcon extends StatelessWidget {
  const PullStateIcon({super.key, required this.state});

  final String state;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final (icon, colour, words) = switch (state) {
      'open' => (Icons.call_split, palette.ok, 'Open'),
      'merged' => (Icons.merge, palette.accent, 'Merged'),
      _ => (Icons.cancel_outlined, palette.muted, 'Closed'),
    };
    return Semantics(
      label: words,
      child: Icon(icon, size: 16, color: colour),
    );
  }
}
