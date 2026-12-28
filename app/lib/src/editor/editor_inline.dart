// Inline atoms, marks on the selected text, and where the selection and caret show.
part of 'editor_controller.dart';

// A dotted host, then maybe a port and a path. No scheme fits, as a colon only leads a port.
final _bareAddress = RegExp(
  r'^(?:[\p{L}\p{N}-]+\.)+(\p{L}[\p{L}\p{N}-]+)(?::\d{1,5})?(?:[/?]\S*|#\S*)?$',
  unicode: true,
);
// `notes.md` or `notes.md#part` names a page, not a host.
final _pageFile = RegExp(r'^[^/?:]+\.md(?:#.*)?$', caseSensitive: false);

bool _isBareAddress(String typed) => _bareAddress.hasMatch(typed) && !_pageFile.hasMatch(typed);

extension EditorInline on EditorController {
  // ---- Inline atoms ----

  // Sets the TeX of the inline math at `offset` in line `lineId`; empty TeX removes it.
  void setInlineMath(int lineId, int offset, String latex) {
    final index = _doc.indexOf(lineId);
    if (index < 0) return;
    final line = _doc[index];
    final run = line.inline.atoms[offset];
    if (run == null || run.atom?['type'] != 'inlineMath') return;
    final math = latex.isEmpty
        ? Inline.empty
        : Inline([
            InlineRun(atomChar, run.marks, {
              ...run.atom!,
              'attrs': {'latex': latex},
            }),
          ]);
    final edit = Edit(_doc)
      ..set(index, line.copyWith(inline: line.inline.splice(offset, offset + 1, math)));
    _commit(edit, EditKind.typing, _here, _here, focus: false);
  }

  // The selected text in one line made inline math, its text the TeX.
  bool selectionToMath() => _edit((edit, range) {
    final line = _doc[range.startLine];
    if (range.startLine != range.endLine || _collapsed(range) || line.kind == LineKind.code) {
      return null;
    }
    final tex = line.inline.slice(range.startOffset, range.endOffset).text.replaceAll(atomChar, '');
    final math = Inline([
      InlineRun(atomChar, const [], {
        'type': 'inlineMath',
        'attrs': {'latex': tex},
      }),
    ]);
    edit.set(
      range.startLine,
      line.copyWith(inline: line.inline.splice(range.startOffset, range.endOffset, math)),
    );
    return DocPosition(line.id, range.startOffset + 1);
  });

  // A link to `href` on the selected text, or none when `href` is empty; only web and mail
  // links are taken, a web address typed without its `https://` too.
  bool setLink(String href) {
    final range = _range();
    final selection = _selection;
    if (range == null || selection == null || _collapsed(range)) return false;
    final typed = href.trim();
    final url = _isBareAddress(typed) ? 'https://$typed' : typed;
    final scheme = Uri.tryParse(url)?.scheme.toLowerCase();
    if (url.isNotEmpty && !const {'http', 'https', 'mailto'}.contains(scheme)) return false;
    final edit = Edit(_doc);
    markRange(edit, range, Mark('link', {'href': url}), remove: url.isEmpty);
    _commit(edit, EditKind.other, selection, selection);
    return true;
  }

  // The addresses the selected text links to, each once.
  Set<String> selectionLinks() {
    final range = _range();
    if (range == null || _collapsed(range)) return const {};
    return {
      for (var at = range.startLine; at <= range.endLine; at++)
        if (_doc[at] case final line when line.isText)
          for (final run in _selectedPart(range, at, line).runs)
            for (final mark in run.marks)
              if (mark.type == 'link') mark.attrs?['href'] as String? ?? '',
    };
  }

  Inline _selectedPart(OrderedRange range, int at, Line line) => line.inline.slice(
    at == range.startLine ? range.startOffset : 0,
    at == range.endLine ? range.endOffset : line.length,
  );

  bool _hasMark(OrderedRange range, String type) {
    for (var at = range.startLine; at <= range.endLine; at++) {
      final line = _doc[at];
      if (!line.isText) continue;
      final from = at == range.startLine ? range.startOffset : 0;
      final to = at == range.endLine ? range.endOffset : line.length;
      if (from < to && !line.inline.hasMark(from, to, type)) return false;
    }
    return true;
  }

  // Whether all the selected text has a mark of `type`, for the toolbar to show it on.
  bool selectionHasMark(String type) {
    final range = _range();
    return range != null && !_collapsed(range) && _hasMark(range, type);
  }

  // The selection's first line's part of it on screen, in global coordinates; null when
  // nothing is selected or that line isn't built.
  Rect? selectionRect() {
    final range = _range();
    if (range == null || _collapsed(range)) return null;
    final line = _doc[range.startLine];
    final render = _handles[line.id]?.render;
    if (render == null) return null;
    final end = range.startLine == range.endLine ? range.endOffset : line.length;
    final boxes = render.getBoxesForSelection(
      TextSelection(baseOffset: range.startOffset, extentOffset: end),
    );
    final first = boxes.isEmpty
        ? render.getLocalRectForCaret(TextPosition(offset: range.startOffset))
        : boxes.first.toRect();
    return render.localToGlobal(first.topLeft) & first.size;
  }

  // Whether the caret's line has the focus, so a phone's keyboard is typing into the page.
  bool get lineFocused {
    final at = _selection?.extent;
    return at != null && (_handles[at.line]?.focusNode?.hasFocus ?? false);
  }

  // The caret's place on screen, in global coordinates.
  Rect? caretRect() {
    final at = _selection?.extent;
    final render = at == null ? null : _handles[at.line]?.render;
    if (render == null) return null;
    final caret = render.getLocalRectForCaret(TextPosition(offset: at!.offset));
    return render.localToGlobal(caret.topLeft) & caret.size;
  }

  // Opens page link `attrs` (a wikilink's) on this page's side: in a new tab behind for a
  // middle-click or Ctrl/⌘+click. A link this device has no access to (`[[?token]]`) does
  // nothing.
  void openLink(Map<Object?, Object?> attrs, {bool middle = false}) {
    final target = (attrs['target'] as String? ?? '').split('#').first.trim();
    if (target.isEmpty || target.startsWith('?')) return;
    final side = RegExp(r'^[a-z]+:(?:[^/:]+:)?').firstMatch(pagePath)?.group(0) ?? '';
    final title = attrs['alias'] as String? ?? target.split('/').last;
    onOpenPage?.call('$side$target.md', title, clickIntent(middle: middle));
  }
}
