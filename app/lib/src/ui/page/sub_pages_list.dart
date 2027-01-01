// The sub-pages a page's text doesn't link to, as rows right after it (docs/03 §4), so none is
// hidden. One the text links to shows where that link stands instead.
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../editor/editor_controller.dart';
import '../../editor/model/linked_pages.dart';
import '../../state/page_paths.dart';
import '../../state/sub_pages.dart';
import '../kit/buttons.dart';
import '../kit/page_row.dart';
import '../kit/tokens.dart';
import 'page_foot_parts.dart';

// The rows are all built at once, so a long list shows this many more at a time.
const _step = 50;

class SubPagesList extends StatefulWidget {
  const SubPagesList({super.key, required this.subPages, required this.editor, this.onOpenPage});

  final SubPages subPages;
  final EditorController editor;
  final void Function(String path, String title, {bool middle})? onOpenPage;

  @override
  State<SubPagesList> createState() => _SubPagesListState();
}

class _SubPagesListState extends State<SubPagesList> {
  // An edit, or the page replaced as another app left it.
  late final _edits = Listenable.merge([widget.editor.revision, widget.editor.layout]);
  late final _linked = ValueNotifier(linkedPages(widget.editor.document));
  final _limit = ValueNotifier(_step);
  late final _shown = Listenable.merge([_linked, _limit, widget.subPages.view]);

  @override
  void initState() {
    super.initState();
    _edits.addListener(_edited);
  }

  @override
  void dispose() {
    _edits.removeListener(_edited);
    _linked.dispose();
    _limit.dispose();
    super.dispose();
  }

  void _edited() {
    final next = linkedPages(widget.editor.document);
    if (!setEquals(next, _linked.value)) _linked.value = next;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _shown,
    builder: (context, _) {
      final view = widget.subPages.view.value;
      final failure = view.failure;
      if (view.pages.isEmpty && failure != null) {
        return Padding(
          padding: const EdgeInsets.only(top: Space.sm),
          child: FootFailed(
            words: 'Couldn’t list the sub-pages. $failure',
            onRetry: widget.subPages.load,
          ),
        );
      }
      final pages = [
        for (final page in view.pages)
          if (!_linked.value.contains(linkKey(plainPath(page.path)))) page,
      ];
      final shown = math.min(pages.length, _limit.value);
      final onOpen = widget.onOpenPage;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final page in pages.take(shown))
            // As far apart as the page's paragraphs (line_shape.dart).
            Padding(
              key: ValueKey(page.path),
              padding: const EdgeInsets.only(top: Space.md),
              child: PageRow(
                title: page.title,
                icon: page.icon,
                onPressed: onOpen == null ? null : () => onOpen(page.path, page.title),
                onMiddleClick: onOpen == null
                    ? null
                    : () => onOpen(page.path, page.title, middle: true),
              ),
            ),
          if (shown < pages.length)
            LabelButton('Show more pages', onPressed: () => _limit.value += _step),
        ],
      );
    },
  );
}
