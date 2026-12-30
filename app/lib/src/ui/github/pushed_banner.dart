// The banner above Pull requests for a branch pushed in the last hour, as on github.com:
// "feature/week had recent pushes 12 minutes ago", with Create pull request, which makes it at
// once with the dialog's defaults, and Edit first… for the dialog itself.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../rust/api/github_live.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'github_words.dart';

class PushedBanner extends StatelessWidget {
  const PushedBanner({
    super.key,
    required this.branches,
    required this.onCreate,
    required this.onEdit,
    required this.onDismiss,
  });

  final ValueListenable<List<BranchInfo>> branches;
  final Future<void> Function(BranchInfo) onCreate;
  final ValueChanged<BranchInfo> onEdit;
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
            onCreate: () => onCreate(branch),
            onEdit: () => onEdit(branch),
            onDismiss: () => onDismiss(branch),
          ),
      ],
    ),
  );
}

class _Notice extends StatefulWidget {
  const _Notice({
    super.key,
    required this.branch,
    required this.onCreate,
    required this.onEdit,
    required this.onDismiss,
  });

  final BranchInfo branch;
  final Future<void> Function() onCreate;
  final VoidCallback onEdit;
  final VoidCallback onDismiss;

  @override
  State<_Notice> createState() => _NoticeState();
}

class _NoticeState extends State<_Notice> {
  var _busy = false;

  Future<void> _create() async {
    setState(() => _busy = true);
    try {
      await widget.onCreate();
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final tones = palette.tones.amber;
    final branch = widget.branch;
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
            Icon(AppIcons.pullRequest, size: 16, color: tones.ink),
            const SizedBox(width: Space.sm),
            // The buttons drop under the words when the row is narrow.
            Expanded(
              child: Wrap(
                spacing: Space.sm,
                runSpacing: Space.xs,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  Text(
                    '${branch.name} had recent pushes, $when',
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: Font.ui, color: tones.ink),
                  ),
                  LabelButton('Create pull request', busy: _busy, onPressed: _create),
                  LabelButton('Edit first…', onPressed: _busy ? null : widget.onEdit),
                ],
              ),
            ),
            const SizedBox(width: Space.xs),
            Pressable(
              label: 'Dismiss',
              onPressed: widget.onDismiss,
              child: Icon(AppIcons.close, size: 16, color: tones.ink),
            ),
          ],
        ),
      ),
    );
  }
}
