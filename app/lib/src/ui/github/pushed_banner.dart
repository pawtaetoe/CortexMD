// The banner above Pull requests for a branch pushed in the last hour, as on github.com:
// "feature/week had recent pushes 12 minutes ago", with Compare & pull request.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../rust/api/github_live.dart';
import '../kit/buttons.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'github_words.dart';

class PushedBanner extends StatelessWidget {
  const PushedBanner({
    super.key,
    required this.branches,
    required this.onCompare,
    required this.onDismiss,
  });

  final ValueListenable<List<BranchInfo>> branches;
  final ValueChanged<BranchInfo> onCompare;
  final ValueChanged<BranchInfo> onDismiss;

  // At most this many show, so a busy repository doesn't push the list away.
  static const _most = 2;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<List<BranchInfo>>(
    valueListenable: branches,
    builder: (context, listed, _) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final branch in listed.take(_most))
          _Notice(
            key: ValueKey('${branch.repo}:${branch.name}'),
            branch: branch,
            onCompare: () => onCompare(branch),
            onDismiss: () => onDismiss(branch),
          ),
      ],
    ),
  );
}

class _Notice extends StatelessWidget {
  const _Notice({
    super.key,
    required this.branch,
    required this.onCompare,
    required this.onDismiss,
  });

  final BranchInfo branch;
  final VoidCallback onCompare;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final tones = palette.tones.amber;
    final when = agoWords(branch.committedAt, DateTime.now().toUtc());
    return TweenAnimationBuilder<double>(
      tween: Tween(begin: 0, end: 1),
      duration: Motion.switchFor(context),
      builder: (context, opacity, child) => Opacity(opacity: opacity, child: child),
      child: Container(
        margin: const EdgeInsets.only(bottom: Space.sm),
        padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.sm),
        decoration: BoxDecoration(
          color: tones.fill,
          borderRadius: BorderRadius.circular(Space.radius),
        ),
        child: Row(
          children: [
            Icon(Icons.call_split, size: 16, color: tones.ink),
            const SizedBox(width: Space.sm),
            Expanded(
              child: Text(
                '${branch.name} had recent pushes, $when',
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui, color: tones.ink),
              ),
            ),
            const SizedBox(width: Space.sm),
            LabelButton('Compare & pull request', onPressed: onCompare),
            const SizedBox(width: Space.xs),
            Pressable(
              label: 'Dismiss',
              onPressed: onDismiss,
              child: Icon(Icons.close, size: 16, color: tones.ink),
            ),
          ],
        ),
      ),
    );
  }
}
