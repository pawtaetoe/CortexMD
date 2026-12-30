// A small status as a soft pill: an icon and a word, so colour is never the only cue.
import 'package:flutter/material.dart';

import '../kit/tokens.dart';

enum ChipTone { neutral, good, bad, waiting }

class StatusChip extends StatelessWidget {
  const StatusChip({
    super.key,
    required this.icon,
    required this.text,
    this.tone = ChipTone.neutral,
  });

  final IconData icon;
  final String text;
  final ChipTone tone;

  @override
  Widget build(BuildContext context) {
    final tones = Palette.of(context).tones;
    final (fill: fill, ink: ink) = switch (tone) {
      ChipTone.neutral => tones.neutral,
      ChipTone.good => tones.green,
      ChipTone.bad => tones.red,
      ChipTone.waiting => tones.amber,
    };
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: Space.tight, vertical: Space.xxs),
      decoration: BoxDecoration(color: fill, borderRadius: BorderRadius.circular(Space.radiusMark)),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          ExcludeSemantics(child: Icon(icon, size: 13, color: ink)),
          const SizedBox(width: Space.xs),
          Flexible(
            child: Text(
              text,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: Font.small, color: ink),
            ),
          ),
        ],
      ),
    );
  }
}
