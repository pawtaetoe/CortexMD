// What the lists under a page's text share (docs/03 §4): Linked from and Pages that mention
// it each have a heading with a count, titles that open their page, and Try again.
import 'package:flutter/material.dart';

import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';

class FootHeading extends StatelessWidget {
  const FootHeading({super.key, required this.title, required this.count});

  final String title;
  final int count;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: Space.sm),
    child: Semantics(
      header: true,
      child: _HeadingWords(title: title, count: '$count'),
    ),
  );
}

// A heading that folds its list, with a caret that turns; `action` shows beside it.
class FootFoldHeading extends StatelessWidget {
  const FootFoldHeading({
    super.key,
    required this.title,
    required this.count,
    required this.open,
    required this.onToggle,
    this.more = false,
    this.action,
  });

  final String title;
  final int count;
  final bool open;
  final VoidCallback onToggle;
  // More than `count` match.
  final bool more;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      // The action goes under the heading where the two don't fit side by side.
      child: Wrap(
        alignment: WrapAlignment.spaceBetween,
        crossAxisAlignment: WrapCrossAlignment.center,
        spacing: Space.sm,
        children: [
          Semantics(
            header: true,
            expanded: open,
            child: Pressable(
              onPressed: onToggle,
              padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.xs),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  AnimatedRotation(
                    turns: open ? 0.25 : 0,
                    duration: Motion.colourFor(context),
                    curve: Motion.curve,
                    child: Icon(AppIcons.collapsed, size: 14, color: palette.faint),
                  ),
                  const SizedBox(width: Space.xs),
                  Flexible(
                    child: _HeadingWords(title: title, count: more ? '$count+' : '$count'),
                  ),
                ],
              ),
            ),
          ),
          ?action,
        ],
      ),
    );
  }
}

class _HeadingWords extends StatelessWidget {
  const _HeadingWords({required this.title, required this.count});

  final String title;
  final String count;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Flexible(
          child: Text(
            title,
            style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text),
          ),
        ),
        const SizedBox(width: Space.sm),
        Text(
          count,
          style: TextStyle(fontSize: Font.small, color: palette.faint),
        ),
      ],
    );
  }
}

// A page's title that opens it.
class FootPageTitle extends StatelessWidget {
  const FootPageTitle({super.key, required this.path, required this.title, required this.onOpen});

  final String path;
  final String title;
  final void Function(String path, String title)? onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = title.isEmpty ? 'Untitled' : title;
    final onOpen = this.onOpen;
    return Pressable(
      label: 'Open $shown',
      onPressed: onOpen == null ? null : () => onOpen(path, shown),
      padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.xxs),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(AppIcons.page, size: 15, color: palette.muted),
          const SizedBox(width: Space.xs),
          Flexible(
            child: Text(
              shown,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w500, color: palette.text),
            ),
          ),
        ],
      ),
    );
  }
}

// Why a list couldn't be read.
class FootFailed extends StatelessWidget {
  const FootFailed({super.key, required this.words, required this.onRetry});

  final String words;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Row(
      children: [
        Expanded(
          child: Text(
            words,
            style: TextStyle(fontSize: Font.ui, color: palette.error),
          ),
        ),
        LabelButton('Try again', onPressed: onRetry),
      ],
    );
  }
}
