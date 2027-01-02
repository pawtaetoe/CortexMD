// Whole blocks: selecting them with Esc, moving, duplicating and turning them into others,
// and taking one out of the page.
part of 'editor_controller.dart';

extension EditorBlocks on EditorController {
  // ---- Block selection ----

  bool get selectingBlocks => _blocks != null;

  // The lines [start, end) of the block at `index`; a folded heading's take its section.
  (int, int) _spanOf(int index) {
    final span = blockAt(_doc, index);
    final folded = _folded.contains(_doc[index].id);
    return (span.start, folded ? sectionEnd(_doc, index) : span.end);
  }

  // The lines [start, end) the blocks selected hold; null when none are.
  (int, int)? _blockRange() {
    final blocks = _blocks;
    if (blocks == null) return null;
    final from = _doc.indexOf(blocks.$1);
    final to = _doc.indexOf(blocks.$2);
    if (from < 0 || to < 0) return null;
    final (first, last) = (_spanOf(from), _spanOf(to));
    return (math.min(first.$1, last.$1), math.max(first.$2, last.$2));
  }

  // Esc: the block at line `lineId`, else the one holding the caret, is selected whole; false
  // with neither.
  bool selectBlock([int? lineId]) {
    final line = lineId ?? _selection?.extent.line;
    final at = line == null ? -1 : _doc.indexOf(line);
    if (!editable || at < 0) return false;
    final first = _doc[blockAt(_doc, at).start].id;
    _blocks = (first, first);
    _showBlocks();
    // The caret goes while blocks are selected; their keys come to the page.
    blocksFocus.requestFocus();
    return true;
  }

  // Shift+Up and Down: the selection reaches a block further that way, or back.
  void extendBlocks(int step) {
    final blocks = _blocks;
    final head = blocks == null ? -1 : _doc.indexOf(blocks.$2);
    if (blocks == null || head < 0) return;
    final span = _spanOf(head);
    var at = step > 0 ? span.$2 : span.$1 - 1;
    while (at >= 0 && at < _doc.length && _shapes[at].hidden) {
      at += step;
    }
    if (at < 0 || at >= _doc.length) return;
    final reached = _doc[blockAt(_doc, at).start].id;
    _blocks = (blocks.$1, reached);
    _showBlocks();
    reveal(reached);
  }

  // Backspace and Delete: the blocks selected go, in one undo step.
  void deleteBlocks() {
    final range = _blockRange();
    if (range == null) return;
    final edit = Edit(_doc);
    final caret = deleteLines(edit, range.$1, range.$2);
    _commit(edit, EditKind.other, _here, DocSelection.collapsed(caret));
  }

  // Ctrl+C: the blocks selected as Markdown.
  void copyBlocks() {
    final range = _blockRange();
    if (range != null) Clipboard.setData(ClipboardData(text: linesMarkdown(range.$1, range.$2)));
  }

  // A click below the page's blocks: typing goes on in its last line when that is an empty
  // paragraph outside any list or quote, else in a new one after it. Sub-pages listed after
  // the text go into it as links first, so the line is under them too.
  void typeBelow() {
    final last = _doc[_doc.length - 1];
    if (!editable) {
      final text = _doc.textLineFrom(_doc.length - 1, -1);
      if (text >= 0) moveCaret(DocPosition(_doc[text].id, _doc[text].length));
      return;
    }
    final listed = subPages?.view.value.besides(linkedPages(_doc)) ?? const [];
    final empty = last.kind == LineKind.paragraph && last.path.isEmpty && last.text.isEmpty;
    if (empty && listed.isEmpty) {
      moveCaret(DocPosition(last.id, 0));
      // Android's Back puts the keyboard away but leaves the focus, which then asks for none.
      _handles[last.id]?.editableKey.currentState?.requestKeyboard();
      return;
    }
    final json = listed.isEmpty ? null : jsonToSave;
    final added = _doc.newLine(LineKind.paragraph, const []);
    final edit = Edit(_doc)
      ..splice(_doc.length, 0, [
        for (final page in listed)
          _doc.newLine(LineKind.paragraph, const [], inline: _linkTo(page.path)),
        added,
      ]);
    _commit(edit, EditKind.other, _here, DocSelection.collapsed(DocPosition(added.id, 0)));
    if (json != null) _unplaced = (version: _version, json: json);
    reveal(added.id);
  }

  // Enter: back to typing, at the end of the last block reached; after a table or other block
  // kept whole, at the start of the text below it.
  void typeAfterBlocks() {
    final blocks = _blocks;
    final head = blocks == null ? -1 : _doc.indexOf(blocks.$2);
    if (head < 0) return;
    final end = _spanOf(head).$2;
    final below = _doc[end - 1].isText || end == _doc.length ? -1 : _doc.textLineFrom(end, 1);
    if (below >= 0) return setSelection(DocSelection.collapsed(DocPosition(_doc[below].id, 0)));
    final line = _doc.textLineFrom(end - 1, -1);
    if (line < 0) return clearBlocks();
    setSelection(DocSelection.collapsed(DocPosition(_doc[line].id, _doc[line].length)));
  }

  // Esc again, or another key: back to typing where the caret was. A table or other block
  // kept whole had none, so nothing moves.
  void clearBlocks() {
    final blocks = _blocks;
    if (blocks == null) return;
    _dropBlocks();
    if (_doc.byId(blocks.$1)?.isText ?? false) _applySelection(focus: true);
  }

  // Tab with blocks selected, or on a page that can't be edited: the focus goes to the first
  // control after the text; Shift+Tab, to the one before it.
  void leaveText({required bool backward}) {
    _dropBlocks();
    focusPastText?.call(backward: backward);
  }

  // Tints the rows selected.
  void _showBlocks() {
    final range = _blockRange();
    for (final handle in _handles.values) {
      final index = _doc.indexOf(handle.lineId);
      handle.blockSelected.value = range != null && index >= range.$1 && index < range.$2;
    }
  }

  // Blocks selected elsewhere than the page (a click in the sidebar) end.
  void _blocksFocusMoved() {
    if (blocksFocus.hasFocus) {
      _blocksLeft = null;
      return;
    }
    if (_blocks != null) _blocksLeft = _blocks;
    _dropBlocks();
  }

  // F6 into the text: the blocks or text selected, or the caret, as they were left, else the
  // start of the text; false on a page with no text.
  bool resumeText() {
    final left = _blocksLeft;
    if (left != null && _doc.indexOf(left.$1) >= 0 && _doc.indexOf(left.$2) >= 0) {
      _blocks = left;
      _showBlocks();
      blocksFocus.requestFocus();
      reveal(left.$2);
      return true;
    }
    if (_range() != null) {
      _applySelection(focus: true);
      return true;
    }
    final first = _doc.textLineFrom(0, 1);
    if (first < 0) return false;
    setSelection(DocSelection.collapsed(DocPosition(_doc[first].id, 0)));
    return true;
  }

  void _dropBlocks() {
    if (_blocks == null) return;
    _blocks = null;
    for (final handle in _handles.values) {
      handle.blockSelected.value = false;
    }
  }

  // ---- Blocks kept whole ----

  // Puts `node` in place of atom line `lineId`'s; typed changes join in one undo step per
  // pause in typing.
  void replaceAtom(int lineId, Map<String, Object?> node, {bool typed = true}) {
    final index = _doc.indexOf(lineId);
    if (index < 0 || _doc[index].isText) return;
    final edit = Edit(_doc)..set(index, _doc[index].withNode(node));
    _commit(edit, typed ? EditKind.typing : EditKind.other, _here, _here, focus: false);
  }

  // Whether atom `lineId` was just put in and opens for editing; asked once, on mount.
  bool takeEditOnMount(int lineId) {
    if (_editOnMount != lineId) return false;
    _editOnMount = null;
    return true;
  }

  // Sets code line `lineId`'s language; null for none. A source block has none.
  void setLanguage(int lineId, String? language) {
    final index = _doc.indexOf(lineId);
    if (index < 0 || _doc[index].kind != LineKind.code || _doc[index].isSource) return;
    final edit = Edit(_doc)..set(index, _doc[index].copyWith(attrs: {'language': language}));
    _commit(edit, EditKind.other, _here, _here);
  }

  // ---- Whole blocks ----

  DocSelection _at(int lineId) {
    final line = _doc.byId(lineId);
    if (line != null && line.isText) return DocSelection.collapsed(DocPosition(lineId, 0));
    return _here;
  }

  // Turns the block at text line `lineId` into `type`; text selected in that line stays
  // selected.
  void turnBlockInto(int lineId, BlockType type) {
    final index = _doc.indexOf(lineId);
    if (index < 0) return;
    final edit = Edit(_doc);
    final here = _here;
    final caret = turnInto(edit, index, type, here.extent.line == lineId ? here.extent.offset : 0);
    if (caret == null) return;
    if (type == BlockType.toggle) _open.add(_doc[index].path.last);
    final within = here.base.line == lineId && here.extent.line == lineId;
    _commit(edit, EditKind.other, here, within ? here : DocSelection.collapsed(caret));
  }

  // The selection's first line when text is selected and that line can turn into another
  // block, for the toolbar's Turn into.
  int? selectedTextLine() {
    final range = _range();
    if (range == null || _collapsed(range)) return null;
    final line = _doc[range.startLine];
    return line.isText ? line.id : null;
  }

  // A block key (Ctrl+Alt+1 and the like): text line `lineId` becomes `type`, or text
  // again when it is that already.
  void toggleBlockType(int lineId, BlockType type) {
    final index = _doc.indexOf(lineId);
    if (index < 0 || !_doc[index].isText) return;
    final now = blockTypeOf(_doc, index);
    turnBlockInto(lineId, now == type ? BlockType.text : type);
  }

  // Drops the block dragged from line `from` before or after the block at line `to`.
  void moveBlockTo(int from, int to, {required bool after}) {
    final edit = Edit(_doc);
    final moved = moveBlock(edit, _doc.indexOf(from), _doc.indexOf(to), after: after);
    if (moved != null) _commit(edit, EditKind.other, _here, _at(moved));
  }

  // Ctrl+Shift+Up and Down: the block at line `lineId` past the block before or after.
  void moveBlockStep(int lineId, int step) {
    final edit = Edit(_doc);
    final moved = moveBlockBy(edit, _doc.indexOf(lineId), step);
    if (moved == null) return;
    final keep = _selection?.extent.line == lineId ? _selection! : _at(moved);
    _commit(edit, EditKind.other, _here, keep);
  }

  void duplicate(int lineId) {
    final edit = Edit(_doc);
    final copy = duplicateBlock(edit, _doc.indexOf(lineId));
    _commit(edit, EditKind.other, _here, _at(copy));
  }

  void deleteBlockAt(int lineId) {
    final edit = Edit(_doc);
    final caret = deleteBlock(edit, _doc.indexOf(lineId));
    _commit(edit, EditKind.other, _here, DocSelection.collapsed(caret));
  }

  // The block at line `lineId` as Markdown, through md-codec.
  String blockMarkdown(int lineId) {
    final span = blockAt(_doc, _doc.indexOf(lineId));
    return linesMarkdown(span.start, span.end);
  }

  // Lines [start, end) as Markdown, through md-codec.
  String linesMarkdown(int start, int end) =>
      backend.markdownOf(_json(_doc.lines.sublist(start, end)));

  static String _json(List<Line> lines) => jsonEncode({'type': 'doc', 'content': nodesOf(lines)});

  // The block at line `lineId` taken out of the page, for Turn into page and Move to: the
  // page's JSON without it, or with a link to page `linkTo` in its place (in its list item,
  // when it was one), and its own JSON. A folded heading takes its section. Null when the
  // block is gone or holds no text.
  ({String page, String block})? takeOut(int lineId, {String? linkTo}) {
    final index = _doc.indexOf(lineId);
    if (index < 0 || blockTitle(lineId) == null) return null;
    final (start, end) = _spanOf(index);
    final span = blockAt(_doc, index);
    final first = _doc[start];
    final item = span.depth < first.path.length && first.path[span.depth].isList;
    final lines = _doc.lines;
    final link = linkTo == null
        ? null
        : _doc.newLine(
            LineKind.paragraph,
            first.path.sublist(0, item ? span.depth + 2 : span.depth),
            inline: _linkTo(linkTo),
          );
    return (
      page: _json([...lines.sublist(0, start), ?link, ...lines.sublist(end)]),
      block: _json(lines.sublist(start, end)),
    );
  }

  // A title for a page made of the block at line `lineId`: its first text, cut at a word
  // within 60 characters. Null when the block holds nothing.
  String? blockTitle(int lineId) {
    const longest = 60;
    final index = _doc.indexOf(lineId);
    if (index < 0) return null;
    final (start, end) = _spanOf(index);
    final lines = _doc.lines.sublist(start, end);
    if (lines.every((line) => line.isText && line.text.trim().isEmpty)) return null;
    final text = lines
        .where((line) => line.isText)
        .map((line) => line.text.replaceAll(atomChar, '').replaceAll(RegExp(r'\s+'), ' ').trim())
        .firstWhere((text) => text.isNotEmpty, orElse: () => '');
    if (text.length <= longest) return text;
    final cut = text.substring(0, longest + 1).lastIndexOf(' ');
    return text.substring(0, cut > 0 ? cut : longest).trimRight();
  }
}
