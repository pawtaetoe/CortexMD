// What the lists under a page's text share (docs/03 §4): Sub-pages, Linked from and Pages that
// mention it each have a heading with a count, titles that open their page, and Try again.
import 'package:flutter/material.dart';

import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';

class FootHeading extends StatelessWidget {
  const FootHeading({
    super.key,
    required this.title,
    required this.count,
    this.more = false,
    this.action,
  });

  final String title;
  final int count;
  // More than `count` match.
  final bool more;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final action = this.action;
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: Row(
        children: [
          Expanded(
            child: Row(
              children: [
                Flexible(
                  child: Semantics(
                    header: true,
                    child: Text(
                      title,
                      style: TextStyle(
                        fontSize: Font.ui,
                        fontWeight: FontWeight.w600,
                        color: palette.text,
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: Space.sm),
                Text(
                  more ? '$count+' : '$count',
                  style: TextStyle(fontSize: Font.small, color: palette.faint),
                ),
              ],
            ),
          ),
          ?action,
        ],
      ),
    );
  }
}

// A page's title that opens it.
class FootPageTitle extends StatelessWidget {
  const FootPageTitle({
    super.key,
    required this.path,
    required this.title,
    required this.onOpen,
    this.icon,
    this.wraps = false,
  });

  final String path;
  final String title;
  final void Function(String path, String title)? onOpen;
  // The page's own icon; the plain page icon without one.
  final String? icon;
  // Whether a long title takes more lines instead of being cut off.
  final bool wraps;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = title.isEmpty ? 'Untitled' : title;
    final onOpen = this.onOpen;
    final icon = this.icon;
    return Pressable(
      label: 'Open $shown',
      onPressed: onOpen == null ? null : () => onOpen(path, shown),
      padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.xxs),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (icon == null)
            Icon(AppIcons.page, size: 15, color: palette.muted)
          else
            ExcludeSemantics(
              child: Text(icon, style: const TextStyle(fontSize: Font.ui)),
            ),
          const SizedBox(width: Space.xs),
          Flexible(
            child: Text(
              shown,
              maxLines: wraps ? null : 1,
              overflow: wraps ? null : TextOverflow.ellipsis,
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
