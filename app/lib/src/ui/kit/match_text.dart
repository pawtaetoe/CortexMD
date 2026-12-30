// One cut-off line with a search's matches in semi-bold on the Selected fill.
import 'package:flutter/material.dart';

import 'tokens.dart';

class MatchText extends StatelessWidget {
  const MatchText(this.text, {super.key, required this.query, required this.style});

  final String text;
  final String query;
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    final words = query.split(RegExp(r'\s+')).where((word) => word.isNotEmpty).map(RegExp.escape);
    final match = TextStyle(
      fontWeight: FontWeight.w600,
      backgroundColor: Palette.of(context).selected,
    );
    final spans = <TextSpan>[];
    if (words.isNotEmpty) {
      text.splitMapJoin(
        RegExp(words.join('|'), caseSensitive: false),
        onMatch: (found) {
          spans.add(TextSpan(text: found[0], style: match));
          return '';
        },
        onNonMatch: (between) {
          if (between.isNotEmpty) spans.add(TextSpan(text: between));
          return '';
        },
      );
    }
    return Text.rich(
      TextSpan(children: spans.isEmpty ? [TextSpan(text: text)] : spans),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: style,
    );
  }
}
