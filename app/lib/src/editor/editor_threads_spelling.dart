// What is marked over the text: review threads under the pointer, and misspelled words.
part of 'editor_controller.dart';

extension EditorThreadsSpelling on EditorController {
  // ---- Review marks ----

  // The pointer at `global` over line `handle`, or leaving it (null): the thread whose
  // mark it is over shows as hovered.
  void hoverAt(LineHandle handle, Offset? global) {
    final review = _review;
    final line = handle.controller;
    if (review == null || line == null) return;
    final id = global == null ? null : _threadUnder(handle, line, global);
    if (id != review.hovered.value) review.hovered.value = id;
  }

  // A click at `global` in line `lineId`: a thread's mark there opens it in the panel.
  void tappedAt(int lineId, Offset global) {
    final handle = _handles[lineId];
    final line = handle?.controller;
    if (_review == null || line == null) return;
    final id = _threadUnder(handle!, line, global);
    if (id != null) _review!.show(focus: id);
  }

  // Alt+↓ (`step` 1) or Alt+↑ (-1): the thread whose passage comes next after the caret, or
  // before it, wrapping around, opens with its passage selected. False on a page without any.
  bool stepThread(int step) {
    final review = _review;
    if (review == null) return false;
    final passages = <({int line, String id, int start, int end})>[];
    for (var index = 0; index < _doc.length; index++) {
      for (final passage in threadsIn(_doc[index].inline)) {
        if (passages.any((seen) => seen.id == passage.id)) continue;
        passages.add((line: index, id: passage.id, start: passage.start, end: passage.end));
      }
    }
    if (passages.isEmpty) return false;
    final range = _range();
    final line = range?.startLine ?? -1;
    final offset = range?.startOffset ?? 0;
    final next = step > 0
        ? passages.firstWhere(
            (each) => each.line > line || (each.line == line && each.start > offset),
            orElse: () => passages.first,
          )
        : passages.lastWhere(
            (each) => each.line < line || (each.line == line && each.start < offset),
            orElse: () => passages.last,
          );
    final id = _doc[next.line].id;
    setSelection(DocSelection(DocPosition(id, next.start), DocPosition(id, next.end)));
    reveal(id);
    review.show(focus: next.id);
    return true;
  }

  static String? _threadUnder(LineHandle handle, LineTextController line, Offset global) {
    final render = handle.render;
    if (render == null) return null;
    final position = render.getPositionForPoint(global);
    final offset = position.affinity == TextAffinity.upstream
        ? position.offset - 1
        : position.offset;
    return threadAt(line.committed, offset);
  }

  // ---- Spelling ----

  // A right-click or long press at `global` in line `lineId`: on a misspelled word, its
  // suggestions open under it, the word selected for Cut and Copy unless the click was in
  // a wider selection. False elsewhere, for the gesture to do what it does.
  bool openSpellMenu(int lineId, Offset global) {
    final handle = _handles[lineId];
    final line = handle?.controller;
    final render = handle?.render;
    if (_spell == null || line == null || render == null) return false;
    final offset = render.getPositionForPoint(global).offset;
    final range = line.misspellingAt(offset);
    if (range == null) return false;
    final index = _doc.indexOf(lineId);
    final selected = _range();
    final inSelection =
        selected != null &&
        !_collapsed(selected) &&
        selected.contains(index) &&
        (selected.startLine != index || selected.startOffset <= offset) &&
        (selected.endLine != index || offset <= selected.endOffset);
    if (!inSelection) {
      setSelection(DocSelection(DocPosition(lineId, range.start), DocPosition(lineId, range.end)));
    }
    final boxes = render.getBoxesForSelection(
      TextSelection(baseOffset: range.start, extentOffset: range.end),
    );
    final box = boxes.isEmpty
        ? Rect.fromLTWH(0, 0, 0, render.preferredLineHeight)
        : boxes.first.toRect();
    openPanel(
      SpellPanel(
        render.localToGlobal(box.topLeft) & box.size,
        lineId,
        range,
        range.textInside(line.text),
      ),
    );
    return true;
  }

  Future<List<String>> spellingSuggestions(String word) =>
      _spell?.suggest(word) ?? Future.value(const []);

  // `word` at `range` of line `lineId` replaced by `replacement`, keeping its marks; nothing
  // when the line no longer holds it there.
  void replaceWord(int lineId, TextRange range, String word, String replacement) {
    final index = _doc.indexOf(lineId);
    if (index < 0) return;
    final line = _doc[index];
    if (range.end > line.length || range.textInside(line.text) != word) return;
    final edit = Edit(_doc);
    final caret = replaceText(
      edit,
      index,
      range.start,
      range.end,
      replacement,
      line.inline.marksAt(range.start + 1),
    );
    _commit(edit, EditKind.other, _here, DocSelection.collapsed(caret));
  }

  Future<void> addToDictionary(String word) => _spell?.add(word) ?? Future.value();

  void ignoreWord(String word) => _spell?.ignore(word);
}
