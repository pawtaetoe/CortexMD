// The parts of Linked from, under a page's text (docs/03 §4): a heading with a count, titles
// that open their page, and Try again.
import 'package:flutter/material.dart';

import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';

class FootHeading extends StatelessWidget {
  const FootHeading({super.key, required this.title, required this.count});

  final String title;
  final int count;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: Semantics(
        header: true,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Flexible(
              child: Text(
                title,
                style: TextStyle(
                  fontSize: Font.ui,
                  fontWeight: FontWeight.w600,
                  color: palette.text,
                ),
              ),
            ),
            const SizedBox(width: Space.sm),
            Text(
              '$count',
              style: TextStyle(fontSize: Font.small, color: palette.faint),
            ),
          ],
        ),
      ),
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
