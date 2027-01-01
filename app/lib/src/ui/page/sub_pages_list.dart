// An empty page's sub-pages, right under its line (docs/03 §4), so a page that only holds
// others doesn't look blank. It goes once the page has text, and a page with no sub-pages
// shows nothing.
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../../editor/editor_controller.dart';
import '../../state/sub_pages.dart';
import '../kit/buttons.dart';
import '../kit/tokens.dart';
import 'page_foot_parts.dart';

// The rows are all built at once, so a long list shows this many more at a time.
const _step = 50;

class SubPagesList extends StatefulWidget {
  const SubPagesList({super.key, required this.subPages, required this.editor, this.onOpenPage});

  final SubPages subPages;
  final EditorController editor;
  final void Function(String path, String title)? onOpenPage;

  @override
  State<SubPagesList> createState() => _SubPagesListState();
}

class _SubPagesListState extends State<SubPagesList> {
  // An edit, or the page replaced as another app left it.
  late final _edits = Listenable.merge([widget.editor.revision, widget.editor.layout]);
  late final _blank = ValueNotifier(widget.editor.document.isBlank);
  final _limit = ValueNotifier(_step);
  late final _shown = Listenable.merge([_blank, _limit, widget.subPages.view]);

  @override
  void initState() {
    super.initState();
    _edits.addListener(_edited);
    widget.subPages.wanted = _blank.value;
  }

  @override
  void dispose() {
    _edits.removeListener(_edited);
    _blank.dispose();
    _limit.dispose();
    super.dispose();
  }

  void _edited() {
    _blank.value = widget.editor.document.isBlank;
    widget.subPages.wanted = _blank.value;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _shown,
    builder: (context, _) {
      final view = widget.subPages.view.value;
      final pages = view.pages;
      final failure = view.failure;
      if (!_blank.value || (pages.isEmpty && failure == null)) return const SizedBox.shrink();
      final shown = math.min(pages.length, _limit.value);
      return Padding(
        padding: const EdgeInsets.only(top: Space.xl),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Divider(height: 1, thickness: 1, color: Palette.of(context).border),
            const SizedBox(height: Space.lg),
            if (pages.isEmpty)
              FootFailed(
                words: 'Couldn’t list the sub-pages. $failure',
                onRetry: widget.subPages.load,
              )
            else ...[
              FootHeading(title: 'Sub-pages', count: pages.length, more: view.more),
              for (final page in pages.take(shown))
                Padding(
                  key: ValueKey(page.path),
                  padding: const EdgeInsets.only(bottom: Space.sm),
                  child: Align(
                    alignment: Alignment.centerLeft,
                    child: FootPageTitle(
                      path: page.path,
                      title: page.title,
                      icon: page.icon,
                      wraps: true,
                      onOpen: widget.onOpenPage,
                    ),
                  ),
                ),
              if (shown < pages.length)
                Align(
                  alignment: Alignment.centerLeft,
                  child: LabelButton('Show more pages', onPressed: () => _limit.value += _step),
                ),
            ],
          ],
        ),
      );
    },
  );
}
