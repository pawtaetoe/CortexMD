// The notices above a page's text about conflict copies (React's CopyNotice and
// CopyOfNotice): a save whose edits overlapped went to a copy, offering Compare and Open copy;
// and a copy names the page it was kept from, offering Compare.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../editor/note_saver.dart';
import '../kit/buttons.dart';
import '../kit/tokens.dart';

// Shows while the last save went to a copy; nothing otherwise. Only it listens to the
// saves, so a save rebuilds it and not the page. `onCompare` is null when the page can't be
// written.
class CopyNotice extends StatelessWidget {
  const CopyNotice({
    super.key,
    required this.saving,
    required this.onOpenCopy,
    required this.onCompare,
  });

  final ValueListenable<SaveState> saving;
  final ValueChanged<String> onOpenCopy;
  final ValueChanged<String>? onCompare;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<SaveState>(
      valueListenable: saving,
      builder: (context, state, _) {
        final compare = onCompare;
        return switch (state) {
          SaveConflict(:final copy) => NoticeBox(
            words:
                'This page changed elsewhere while you were typing, and the changes overlapped. '
                'Your version was kept as a copy, and this shows the page as it is now.',
            actions: [
              if (compare != null) LabelButton('Compare', onPressed: () => compare(copy)),
              LabelButton('Open copy', onPressed: () => onOpenCopy(copy)),
            ],
          ),
          SaveDeleted(:final copy) => NoticeBox(
            words: 'This page was deleted elsewhere. What you typed was kept as a copy.',
            actions: [LabelButton('Open copy', onPressed: () => onOpenCopy(copy))],
          ),
          _ => const SizedBox.shrink(),
        };
      },
    );
  }
}

// On a conflict copy: names the page it was kept from (`originalTitle`, null once that page
// isn't beside it), with Compare when there is something to compare and it can be written.
class CopyOfNotice extends StatelessWidget {
  const CopyOfNotice({super.key, required this.originalTitle, required this.onCompare});

  final String? originalTitle;
  final VoidCallback? onCompare;

  @override
  Widget build(BuildContext context) {
    final compare = onCompare;
    return NoticeBox(
      words: originalTitle == null
          ? 'A copy kept when edits to a page overlapped. The page it was kept from isn’t '
                'beside it anymore.'
          : 'A copy of “$originalTitle”, kept when edits to it overlapped.',
      actions: [if (compare != null) LabelButton('Compare', onPressed: compare)],
    );
  }
}

// A soft amber box with a warning mark, the words and their buttons; read out when it shows.
// `quiet` makes it grey with an info mark, for news that isn't a warning; `below` goes under
// the words, as a list of pages; `label` names it for screen readers.
class NoticeBox extends StatelessWidget {
  const NoticeBox({
    super.key,
    required this.words,
    required this.actions,
    this.quiet = false,
    this.below,
    this.label,
    this.margin = const EdgeInsets.only(bottom: Space.md),
  });

  final EdgeInsets margin;
  final String words;
  final List<Widget> actions;
  final bool quiet;
  final Widget? below;
  final String? label;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final tint = quiet ? palette.muted : palette.attention;
    final text = Text(
      words,
      style: TextStyle(fontSize: Font.ui, height: 1.45, color: palette.text),
    );
    return Padding(
      padding: margin,
      child: Semantics(
        liveRegion: true,
        container: true,
        label: label,
        child: Container(
          padding: const EdgeInsets.all(Space.md),
          decoration: BoxDecoration(
            color: tint.withAlpha(quiet ? 16 : 24),
            borderRadius: BorderRadius.circular(Space.radius),
            border: Border.all(color: tint.withAlpha(quiet ? 60 : 90)),
          ),
          child: Wrap(
            spacing: Space.sm,
            runSpacing: Space.sm,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Row(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Padding(
                    padding: const EdgeInsets.only(top: Space.xxs),
                    child: ExcludeSemantics(
                      child: Icon(
                        quiet ? Icons.info_outline : Icons.warning_amber_rounded,
                        size: 16,
                        color: tint,
                      ),
                    ),
                  ),
                  const SizedBox(width: Space.sm),
                  Flexible(
                    child: switch (below) {
                      final below? => Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [text, below],
                      ),
                      null => text,
                    },
                  ),
                ],
              ),
              ...actions,
            ],
          ),
        ),
      ),
    );
  }
}
