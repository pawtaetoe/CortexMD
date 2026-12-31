// A small status: an icon and a word in its ink, so colour is never the only cue. No fill,
// as a grey box means code.
import 'package:flutter/material.dart';

import '../kit/tokens.dart';

enum ChipTone { neutral, good, bad, waiting }

class StatusChip extends StatelessWidget {
  const StatusChip({
    super.key,
    required this.icon,
    required this.text,
    this.tone = ChipTone.neutral,
    this.maxLines = 1,
  });

  final IconData icon;
  final String text;
  final ChipTone tone;
  // Null wraps the words whole.
  final int? maxLines;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final ink = switch (tone) {
      ChipTone.neutral => palette.muted,
      ChipTone.good => palette.ok,
      ChipTone.bad => palette.error,
      ChipTone.waiting => palette.warn,
    };
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.xxs),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          ExcludeSemantics(child: Icon(icon, size: 13, color: ink)),
          const SizedBox(width: Space.xs),
          Flexible(
            child: Text(
              text,
              maxLines: maxLines,
              overflow: maxLines == null ? null : TextOverflow.ellipsis,
              style: TextStyle(fontSize: Font.small, color: ink),
            ),
          ),
        ],
      ),
    );
  }
}
