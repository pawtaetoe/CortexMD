// A page's outline, from its ⋯ menu: its headings, each indented by its level under the
// page's top one; choosing one moves the caret to it and scrolls it into view.
import 'package:flutter/widgets.dart';

import '../../state/page_store.dart';
import '../kit/popup.dart';

// Shows the outline of the page at `path`, open in an editor, from `context`.
Future<void> showOutline(BuildContext context, PageStore pages, String path) {
  final editor = pages.editorOf(path);
  final headings = editor?.headings() ?? const [];
  final top = headings.isEmpty
      ? 1
      : headings.map((heading) => heading.level).reduce((a, b) => a < b ? a : b);
  return showMenuFrom(context, [
    const MenuHeading('Outline'),
    if (headings.isEmpty) const MenuNote(lines: ['No headings']),
    for (final heading in headings)
      MenuEntry(
        heading.text,
        // Only into the editor it was listed from, should the page have closed meanwhile.
        () {
          if (identical(pages.editorOf(path), editor)) editor!.jumpToHeading(heading.id);
        },
        indent: heading.level - top,
      ),
  ]);
}
