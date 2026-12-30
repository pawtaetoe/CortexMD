// A page beside another text of it, as Compare versions and History show them: the lines that
// differ under a note saying which are whose, or why they couldn't be read.
import 'package:flutter/material.dart';

import '../rust/api/spaces.dart';
import 'diff_hunk.dart';
import 'kit/buttons.dart';
import 'kit/hands.dart';
import 'kit/tokens.dart';
import 'page/hands_line.dart';

// The text a page is compared with. `place` ends the note; `spoken` is read before its lines, so
// a side doesn't hang on its colour.
enum OtherText {
  copy(place: 'in your copy', spoken: 'Your copy:'),
  version(place: 'in this version', spoken: 'This version:');

  const OtherText({required this.place, required this.spoken});

  final String place;
  final String spoken;
}

TextStyle comparedWords(Palette palette) =>
    TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted);

// `hunks` under their note: removed lines are on the page, added ones in `other`. A copy is
// the person's own, so its words take their mark; `name` gives its initial.
List<Widget> comparedLines(
  Palette palette,
  List<List<DiffLine>> hunks,
  OtherText other, {
  String? name,
}) {
  const page = 'Struck lines, marked −, are on the page now.';
  final theirs = 'Underlined lines, marked +, are ${other.place}.';
  final words = comparedWords(palette);
  return [
    if (other == OtherText.copy) ...[
      Text(page, style: words),
      const SizedBox(height: Space.xs),
      HandWords(
        mark: PersonMark(name: name ?? 'You', label: 'You'),
        words: theirs,
        style: words,
      ),
    ] else
      Text('$page $theirs', style: words),
    const SizedBox(height: Space.sm),
    // Each is read out on its own, not all as one.
    for (final hunk in hunks)
      Semantics(
        container: true,
        child: DiffHunk(
          lines: hunk,
          spoken: {'removed': 'On the page now:', 'added': other.spoken},
        ),
      ),
  ];
}

class CompareFailed extends StatelessWidget {
  const CompareFailed(this.words, {super.key, required this.onRetry});

  final String words;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Semantics(
          liveRegion: true,
          child: Text(words, style: comparedWords(palette).copyWith(color: palette.error)),
        ),
        const SizedBox(height: Space.sm),
        LabelButton('Try again', onPressed: onRetry),
      ],
    );
  }
}
