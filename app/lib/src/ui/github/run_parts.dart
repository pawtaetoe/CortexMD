// How a CI run, job or step stands, as a pill with an icon and a word as well as its colour.
import 'package:flutter/material.dart';

import '../kit/app_icons.dart';
import '../kit/tokens.dart';
import 'github_words.dart';
import 'status_chip.dart';

// A step's state as one icon, said in words to a screen reader.
class StepIcon extends StatelessWidget {
  const StepIcon({super.key, required this.status, required this.conclusion});

  final String status;
  final String? conclusion;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final (icon, colour) = switch ((status, conclusion)) {
      (_, 'success') => (AppIcons.success, palette.ok),
      (_, 'failure' || 'timed_out') => (AppIcons.failed, palette.error),
      (_, String _) => (AppIcons.runStopped, palette.muted),
      ('in_progress', _) => (AppIcons.running, palette.attention),
      _ => (AppIcons.waiting, palette.muted),
    };
    return Icon(icon, size: 15, color: colour, semanticLabel: runStateWords(status, conclusion));
  }
}

class RunStateChip extends StatelessWidget {
  const RunStateChip({super.key, required this.status, required this.conclusion});

  final String? status;
  final String? conclusion;

  @override
  Widget build(BuildContext context) {
    final words = runStateWords(status, conclusion);
    return switch ((status, conclusion)) {
      (_, 'success') => StatusChip(icon: AppIcons.success, text: words, tone: ChipTone.good),
      (_, 'failure' || 'timed_out') => StatusChip(
        icon: AppIcons.failed,
        text: words,
        tone: ChipTone.bad,
      ),
      (_, String _) => StatusChip(icon: AppIcons.runStopped, text: words),
      ('in_progress' || 'queued', _) => StatusChip(
        icon: AppIcons.waiting,
        text: words,
        tone: ChipTone.waiting,
      ),
      _ => StatusChip(icon: AppIcons.waiting, text: words),
    };
  }
}
