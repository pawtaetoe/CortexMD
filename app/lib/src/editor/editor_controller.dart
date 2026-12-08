// The editor's state and its changes: the document's lines, the selection across them,
// and the undo log. Every change goes through `_commit`, which records it, brings the
// mounted rows' text and selection up to date, and rebuilds only rows whose shape changed.
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'line_handle.dart';
import 'line_shape.dart';
import 'line_text_controller.dart';
import 'markdown_codec.dart';
import 'model/document.dart';
import 'model/edits.dart';
import 'model/history.dart';
import 'model/inline.dart';
import 'model/line.dart';
import 'model/selection.dart';

const _noSelection = TextSelection.collapsed(offset: -1);

class EditorController {
  EditorController({required EditorDocument document, required this.codec, required this.look})
    : _doc = document,
      _shapes = shapesOf(document);

  final MarkdownCodec codec;
  final InlineLook look;
  // Told after every change to the document, for saving.
  VoidCallback? onEdited;
  // Scrolls line `index` into view when its row isn't built; set by the view.
  void Function(int index)? revealIndex;

  EditorDocument _doc;
  List<LineShape> _shapes;
  final _history = History();
  final _handles = <int, LineHandle>{};
  // Bumped when lines come, go or move, so the list rebuilds; and when the whole document
  // is replaced, so every row starts again.
  final layout = ValueNotifier(0);
  int generation = 0;
  DocSelection? _selection;
  int _version = 0;
  // The x the caret keeps over up and down moves between lines.
  double? _goalX;
  // Text typed next joins the deletion of the selection it replaced, as one undo step.
  bool _joinNextTyping = false;
  // Marks toggled with no text selected, for what is typed there next.
  ({DocPosition at, List<Mark> marks})? _pendingMarks;
  // Where a drag across lines started.
  DocPosition? _dragAnchor;
  int? _focusOnMount;

  EditorDocument get document => _doc;

  DocSelection? get selection => _selection;

  // Counts changes, so a save knows whether more came while it ran.
  int get version => _version;

  bool get canUndo => _history.canUndo;

  String toJsonString() => jsonEncode(_doc.toJson());

  int get lineCount => _doc.length;

  int idAt(int index) => _doc[index].id;

  Line lineAt(int index) => _doc[index];

  LineHandle? handleOf(int id) => _handles[id];

  // ---- Rows ----

  // The row of line `id` is being built.
  LineHandle mount(int id) {
    final index = _doc.indexOf(id);
    final line = _doc[index];
    final handle = LineHandle(
      lineId: id,
      shape: _shapes[index],
      controller: line.isText
          ? LineTextController(
              lineId: id,
              inline: line.inline,
              look: look,
              onChanged: _lineChanged,
              selection: _sliceFor(index),
            )
          : null,
    );
    handle.focusNode?.onKeyEvent = (_, event) =>
        keyHandler?.call(handle, event) ?? KeyEventResult.ignored;
    handle.selected.value = !line.isText && (_range()?.contains(index) ?? false);
    _handles[id] = handle;
    if (_focusOnMount == id) {
      _focusOnMount = null;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (identical(_handles[id], handle)) handle.focusNode?.requestFocus();
      });
    }
    return handle;
  }

  // Key handling, set by the view (editor_keys.dart).
  KeyEventResult Function(LineHandle handle, KeyEvent event)? keyHandler;

  void unmount(LineHandle handle) {
    if (identical(_handles[handle.lineId], handle)) _handles.remove(handle.lineId);
    handle.dispose();
  }

  // ---- Selection ----

  OrderedRange? _range() => _selection == null ? null : OrderedRange.of(_doc, _selection!);

  TextSelection _sliceFor(int index) =>
      _range()?.sliceOf(index, _doc[index].length) ?? _noSelection;

  // Selects `next` and shows it: each row its slice, the focus in its first line.
  void setSelection(DocSelection next, {bool focus = true}) {
    _selection = next;
    _joinNextTyping = false;
    _applySelection(focus: focus);
  }

  void _applySelection({required bool focus}) {
    final range = _range();
    for (final handle in _handles.values) {
      final index = _doc.indexOf(handle.lineId);
      if (index < 0) continue;
      final controller = handle.controller;
      if (controller == null) {
        handle.selected.value =
            range != null && range.startLine != range.endLine && range.contains(index);
      } else if (!controller.composing) {
        controller.showSelection(range?.sliceOf(index, _doc[index].length) ?? _noSelection);
      }
    }
    if (!focus || range == null) return;
    _focus(_doc[range.startLine].id);
    if (_selection!.isCrossLine) reveal(_selection!.extent.line);
  }

  void _focus(int id) {
    final node = _handles[id]?.focusNode;
    if (node != null) {
      if (!node.hasFocus) node.requestFocus();
      return;
    }
    _focusOnMount = id;
    revealIndex?.call(_doc.indexOf(id));
  }

  // Scrolls line `id` into view.
  void reveal(int id) {
    final context = _handles[id]?.editableKey.currentContext;
    if (context == null) {
      revealIndex?.call(_doc.indexOf(id));
      return;
    }
    Scrollable.ensureVisible(
      context,
      alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
    );
    Scrollable.ensureVisible(
      context,
      alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtStart,
    );
  }

  // Moves the selection's moving end to `to`, keeping where it started.
  void extendTo(DocPosition to) {
    final base = _selection?.base ?? to;
    setSelection(DocSelection(base, to));
  }

  // Ctrl+A: the first press selects the line's text (left to EditableText), the next the
  // whole page. True when it selected the page.
  bool selectAll() {
    final first = _doc.textLineFrom(0, 1);
    final last = _doc.textLineFrom(_doc.length - 1, -1);
    final range = _range();
    if (first < 0 || range == null) return false;
    final wholeLine =
        range.startLine == range.endLine &&
        range.startOffset == 0 &&
        range.endOffset == _doc[range.startLine].length;
    if (range.startLine == range.endLine && !wholeLine) return false;
    setSelection(
      DocSelection(DocPosition(_doc[first].id, 0), DocPosition(_doc[last].id, _doc[last].length)),
    );
    return true;
  }

  // ---- Typing ----

  void _lineChanged(LineTextController line, TextEditingValue before) {
    final index = _doc.indexOf(line.lineId);
    if (index < 0) return;
    final next = line.value;
    if (next.text != line.committed.text) {
      if (line.composing) return;
      if (_selection?.isCrossLine ?? false) {
        _typeOverLines(line, next);
      } else {
        _typed(line, index, before, next);
      }
      return;
    }
    if (!next.selection.isValid) return;
    final now = DocSelection.inLine(line.lineId, next.selection);
    if (now == _selection) return;
    final wasCrossLine = _selection?.isCrossLine ?? false;
    _selection = now;
    _goalX = null;
    _joinNextTyping = false;
    // Back in one line (a click, or a drag returning): the other slices go, and this line
    // takes the focus.
    if (wasCrossLine) _applySelection(focus: true);
  }

  // Text EditableText changed in one line: recorded as typing.
  void _typed(LineTextController line, int index, TextEditingValue before, TextEditingValue next) {
    final old = line.committed.text;
    final now = next.text;
    var prefix = 0;
    final shortest = old.length < now.length ? old.length : now.length;
    while (prefix < shortest && old.codeUnitAt(prefix) == now.codeUnitAt(prefix)) {
      prefix++;
    }
    var suffix = 0;
    while (suffix < shortest - prefix &&
        old.codeUnitAt(old.length - 1 - suffix) == now.codeUnitAt(now.length - 1 - suffix)) {
      suffix++;
    }
    final inserted = now.substring(prefix, now.length - suffix);
    final at = DocPosition(line.lineId, prefix);
    final pending = _pendingMarks;
    final marks = pending != null && pending.at == at
        ? pending.marks
        : line.committed.marksAt(prefix);
    _pendingMarks = null;
    final edit = Edit(_doc);
    replaceText(edit, index, prefix, old.length - suffix, inserted, marks);
    final changed = _doc[index].inline;
    if (changed.text == now) {
      line.commit(changed);
    } else {
      // Stray atom characters were dropped: the caret follows what was kept.
      line.show(changed, TextSelection.collapsed(offset: changed.length - suffix));
    }
    final after = DocSelection.inLine(line.lineId, line.selection);
    final from = _selection ?? DocSelection.inLine(line.lineId, before.selection);
    _commit(edit, EditKind.typing, from, after, typed: line);
    if (inserted.endsWith(' ') && line.selection.isCollapsed) {
      final shortcut = Edit(_doc);
      final caret = markdownShortcut(shortcut, index, line.selection.extentOffset);
      if (caret != null) _commit(shortcut, EditKind.other, after, DocSelection.collapsed(caret));
    }
  }

  // Text arrived in the focused first line of a selection across lines before its keys
  // could take the selection out (an input method that filters keys first): the selection
  // is deleted, and what was typed over the line's slice is put back at its start.
  void _typeOverLines(LineTextController line, TextEditingValue next) {
    final range = _range()!;
    final first = _doc[range.startLine];
    if (first.id != line.lineId || next.text.length < range.startOffset) {
      line.show(line.committed, _sliceFor(_doc.indexOf(line.lineId)));
      return;
    }
    final typed = next.text.substring(range.startOffset);
    final edit = Edit(_doc);
    final caret = deleteRange(edit, range);
    _commit(edit, EditKind.other, _selection!, DocSelection.collapsed(caret), typed: line);
    final merged = _doc.byId(line.lineId)!.inline;
    line.commit(merged);
    final at = range.startOffset;
    final shown = TextEditingValue(
      text: merged.text.substring(0, at) + typed + merged.text.substring(at),
      selection: TextSelection.collapsed(offset: at + typed.length),
      composing: next.composing,
    );
    line.showValue(shown);
    _joinNextTyping = true;
    if (!line.composing) {
      _typed(
        line,
        _doc.indexOf(line.lineId),
        TextEditingValue(
          text: merged.text,
          selection: TextSelection.collapsed(offset: at),
        ),
        shown,
      );
    }
  }

  // ---- Changes ----

  void _commit(
    Edit edit,
    EditKind kind,
    DocSelection before,
    DocSelection after, {
    LineTextController? typed,
  }) {
    if (edit.isEmpty) return;
    final done = Transaction(edit.steps, before, after, kind, DateTime.now());
    if (_joinNextTyping && kind == EditKind.typing) {
      _history.extendLast(done);
    } else {
      _history.record(done);
    }
    _joinNextTyping = false;
    _changed(edit.steps, after, typed: typed);
  }

  // After steps were applied (or taken back): the rows they touched show their lines, the
  // shapes are worked out again if any line's type, place or containers changed, and
  // `selection` is shown.
  void _changed(List<Step> steps, DocSelection selection, {LineTextController? typed}) {
    _version++;
    _selection = selection;
    var reshaped = false;
    var relisted = false;
    final touched = <int>{};
    for (final step in steps) {
      touched
        ..addAll(step.inserted.map((line) => line.id))
        ..addAll(step.removed.map((line) => line.id));
      if (step.removed.length != step.inserted.length) {
        reshaped = relisted = true;
        continue;
      }
      for (var at = 0; at < step.removed.length; at++) {
        final (was, now) = (step.removed[at], step.inserted[at]);
        if (was.id != now.id) {
          reshaped = relisted = true;
        } else if (was.kind != now.kind ||
            !listEquals(was.path, now.path) ||
            !mapEquals(was.attrs, now.attrs)) {
          reshaped = true;
        }
      }
    }
    if (reshaped) {
      _shapes = shapesOf(_doc);
      for (final handle in _handles.values) {
        final index = _doc.indexOf(handle.lineId);
        if (index >= 0) handle.shape.value = _shapes[index];
      }
    }
    for (final id in touched) {
      final controller = _handles[id]?.controller;
      final index = _doc.indexOf(id);
      if (controller == null || index < 0 || identical(controller, typed)) continue;
      controller.show(_doc[index].inline, _sliceFor(index));
    }
    if (relisted) layout.value++;
    _applySelection(focus: true);
    onEdited?.call();
  }

  void undo() {
    final done = _history.undo(_doc);
    if (done != null) _changed(done.steps, done.before);
  }

  void redo() {
    final done = _history.redo(_doc);
    if (done != null) _changed(done.steps, done.after);
  }

  // Runs `change` on a new edit at the selection and records it; `change` returns where
  // the caret goes, or null when it changed nothing.
  bool _edit(
    DocPosition? Function(Edit edit, OrderedRange range) change, {
    bool keepSelection = false,
  }) {
    final range = _range();
    final before = _selection;
    if (range == null || before == null) return false;
    final edit = Edit(_doc);
    final caret = change(edit, range);
    if (caret == null) {
      assert(edit.isEmpty, 'A change that applies must say where the caret goes.');
      return false;
    }
    _commit(edit, EditKind.other, before, keepSelection ? before : DocSelection.collapsed(caret));
    return true;
  }

  static bool _collapsed(OrderedRange range) =>
      range.startLine == range.endLine && range.startOffset == range.endOffset;

  // The next text typed joins the last change in one undo step (typing over a selection).
  void joinNextTyping() => _joinNextTyping = true;

  // Deletes the selected text, joining the lines it spans.
  bool deleteSelection() =>
      _edit((edit, range) => _collapsed(range) ? null : deleteRange(edit, range));

  // Enter: the selection goes, then the line splits at the caret.
  bool splitLineAtCaret() => _edit((edit, range) {
    final caret = _collapsed(range) ? null : deleteRange(edit, range);
    final at = caret == null ? range.startLine : _doc.indexOf(caret.line);
    final line = _doc[at];
    final offset = caret?.offset ?? range.startOffset;
    final depth = line.itemDepth;
    // Enter on an empty list item takes it out a level; in an empty last line of a quote
    // or callout, out of it.
    if (line.text.isEmpty && depth >= 0 && startsFrame(_doc, at, depth)) {
      return outdentItem(edit, at) || liftItem(edit, at) ? DocPosition(line.id, 0) : null;
    }
    if (line.text.isEmpty &&
        line.path.isNotEmpty &&
        line.path.last.isQuote &&
        !startsFrame(_doc, at, line.path.length - 1) &&
        frameEnd(_doc, at, line.path.length - 1) == at + 1) {
      edit.set(at, line.withPath(line.path.sublist(0, line.path.length - 1)));
      return DocPosition(line.id, 0);
    }
    return splitLine(edit, at, offset);
  });

  // Backspace at the start of a line (see `joinBackward`).
  bool joinLineBackward() => _edit((edit, range) => joinBackward(edit, range.startLine));

  // Delete at the end of a line.
  bool joinLineForward() => _edit((edit, range) => joinForward(edit, range.startLine));

  // Tab and Shift+Tab: each list item the selection touches moves in or out a level.
  bool indent({required bool outward}) => _edit((edit, range) {
    var changed = false;
    final ids = [for (var at = range.startLine; at <= range.endLine; at++) _doc[at].id];
    final seen = <Frame>{};
    for (final id in outward ? ids.reversed : ids) {
      final at = _doc.indexOf(id);
      final depth = _doc[at].itemDepth;
      if (depth < 0 || !seen.add(_doc[at].path[depth])) continue;
      changed = (outward ? outdentItem(edit, at) : indentItem(edit, at)) || changed;
    }
    return changed ? _selection!.extent : null;
  }, keepSelection: true);

  // Inserts `text` at the caret, replacing the selection.
  bool insertText(String text) => _edit((edit, range) {
    final caret = _collapsed(range) ? null : deleteRange(edit, range);
    final at = caret == null ? range.startLine : _doc.indexOf(caret.line);
    final offset = caret?.offset ?? range.startOffset;
    return replaceText(edit, at, offset, offset, text, _doc[at].inline.marksAt(offset));
  });

  // Bold, italic, code or strike on the selection; with none, on what is typed next.
  void toggleMark(Mark mark) {
    final range = _range();
    final selection = _selection;
    if (range == null || selection == null) return;
    if (_collapsed(range)) {
      final at = selection.extent;
      final pending = _pendingMarks;
      final current = pending != null && pending.at == at
          ? pending.marks
          : _doc[range.startLine].inline.marksAt(at.offset);
      final has = current.any((one) => one.type == mark.type);
      _pendingMarks = (
        at: at,
        marks: has
            ? [
                for (final m in current)
                  if (m.type != mark.type) m,
              ]
            : [...current, mark],
      );
      return;
    }
    final edit = Edit(_doc);
    if (markRange(edit, range, mark)) _commit(edit, EditKind.other, selection, selection);
  }

  // Ticks or unticks the task whose item is `item`.
  void toggleTask(Frame item) {
    final selection = _selection ?? DocSelection.collapsed(DocPosition(_doc[0].id, 0));
    final edit = Edit(_doc);
    setChecked(edit, item, item.attrs?['checked'] != true);
    _commit(edit, EditKind.other, selection, selection);
  }

  // Shows `next` (the note as another app or a merge left it) in place of the document,
  // the caret kept at the same line and offset as far as they still exist. Not undoable.
  void replaceDocument(EditorDocument next) {
    final range = _range();
    _doc = next;
    _shapes = shapesOf(next);
    _history.clear();
    _version++;
    generation++;
    _pendingMarks = null;
    if (range != null) {
      final at = range.startLine.clamp(0, next.length - 1);
      final line = next.textLineFrom(at, 1) >= 0
          ? next.textLineFrom(at, 1)
          : next.textLineFrom(at, -1);
      _selection = line < 0
          ? null
          : DocSelection.collapsed(
              DocPosition(next[line].id, range.startOffset.clamp(0, next[line].length)),
            );
      if (_selection != null) _focusOnMount = _selection!.base.line;
    }
    layout.value++;
  }

  // ---- Clipboard ----

  // The selection as Markdown through md-codec: one line's text as inline Markdown (a code
  // line's as plain text), several lines with their blocks.
  String? selectionMarkdown() {
    final range = _range();
    if (range == null || _collapsed(range)) return null;
    if (range.startLine == range.endLine) {
      final line = _doc[range.startLine];
      final slice = line.inline.slice(range.startOffset, range.endOffset);
      if (line.kind == LineKind.code) return slice.text;
      final markdown = codec.markdownOf(
        jsonEncode({
          'type': 'doc',
          'content': [
            {'type': 'paragraph', 'content': slice.toJson()},
          ],
        }),
      );
      return markdown.endsWith('\n') ? markdown.substring(0, markdown.length - 1) : markdown;
    }
    final lines = [
      for (var at = range.startLine; at <= range.endLine; at++)
        _doc[at].isText
            ? _doc[at].copyWith(
                inline: _doc[at].inline.slice(
                  at == range.startLine ? range.startOffset : 0,
                  at == range.endLine ? range.endOffset : null,
                ),
              )
            : _doc[at],
    ];
    return codec.markdownOf(jsonEncode({'type': 'doc', 'content': nodesOf(lines)}));
  }

  Future<void> copy() async {
    final markdown = selectionMarkdown();
    if (markdown != null) await Clipboard.setData(ClipboardData(text: markdown));
  }

  Future<void> cut() async {
    await copy();
    deleteSelection();
  }

  // Pastes the clipboard's Markdown, read through md-codec: one paragraph goes into the
  // line at the caret; more blocks split the line around them, inside its containers.
  Future<void> paste() async {
    final text = (await Clipboard.getData(Clipboard.kTextPlain))?.text;
    if (text == null || text.isEmpty) return;
    _edit((edit, range) {
      final caret = _collapsed(range) ? null : deleteRange(edit, range);
      final at = caret == null ? range.startLine : _doc.indexOf(caret.line);
      final offset = caret?.offset ?? range.startOffset;
      final line = _doc[at];
      if (line.kind == LineKind.code) return replaceText(edit, at, offset, offset, text, const []);
      final pasted = EditorDocument.fromJson(
        (jsonDecode(codec.docOf(text)) as Map).cast<String, Object?>(),
      ).lines;
      bool plain(Line pasted) => pasted.kind == LineKind.paragraph && pasted.path.isEmpty;
      if (pasted.length == 1 && plain(pasted.single)) {
        edit.set(
          at,
          line.copyWith(inline: line.inline.splice(offset, offset, pasted.single.inline)),
        );
        return DocPosition(line.id, offset + pasted.single.inline.length);
      }
      final head = line.inline.slice(0, offset);
      final tail = line.inline.slice(offset);
      final leading = plain(pasted.first);
      final rest = [
        for (final one in leading ? pasted.skip(1) : pasted) _doc.adopt(one, line.path),
      ];
      final lines = [line.copyWith(inline: leading ? head + pasted.first.inline : head), ...rest];
      final last = lines.last;
      if (rest.isNotEmpty && last.kind == LineKind.paragraph && listEquals(last.path, line.path)) {
        lines.last = last.copyWith(inline: last.inline + tail);
        edit.splice(at, 1, lines);
        return DocPosition(last.id, last.length);
      }
      final after = _doc.newLine(LineKind.paragraph, line.path, inline: tail);
      edit.splice(at, 1, [...lines, after]);
      return DocPosition(after.id, 0);
    });
  }

  // ---- Pointer ----

  // The text position under `global`, in the nearest built text line.
  DocPosition? positionAt(Offset global) {
    LineHandle? nearest;
    var distance = double.infinity;
    for (final handle in _handles.values) {
      final render = handle.render;
      if (render == null) continue;
      final top = render.localToGlobal(Offset.zero).dy;
      final bottom = top + render.size.height;
      final away = global.dy < top
          ? top - global.dy
          : (global.dy > bottom ? global.dy - bottom : 0.0);
      if (away < distance) {
        distance = away;
        nearest = handle;
      }
    }
    if (nearest == null) return null;
    return DocPosition(nearest.lineId, nearest.render!.getPositionForPoint(global).offset);
  }

  void dragStarted(DocPosition at) => _dragAnchor = at;

  // A drag from one line reaching `global`; true when it reached another line, which this
  // then selects across.
  bool dragged(Offset global) {
    final anchor = _dragAnchor;
    final to = anchor == null ? null : positionAt(global);
    if (anchor == null || to == null || to.line == anchor.line) return false;
    setSelection(DocSelection(anchor, to));
    return true;
  }

  // ---- Caret motion ----

  // `from` moved by one character (`step` -1 or 1), into the next text line at an edge.
  DocPosition? stepped(DocPosition from, int step) {
    final index = _doc.indexOf(from.line);
    final text = _doc[index].text;
    if (step < 0 && from.offset > 0) {
      final wide = from.offset > 1 && _isLowSurrogate(text.codeUnitAt(from.offset - 1));
      return DocPosition(from.line, from.offset - (wide ? 2 : 1));
    }
    if (step > 0 && from.offset < text.length) {
      final wide = from.offset < text.length - 1 && _isHighSurrogate(text.codeUnitAt(from.offset));
      return DocPosition(from.line, from.offset + (wide ? 2 : 1));
    }
    final next = _doc.textLineFrom(index + step, step);
    if (next < 0) return null;
    return DocPosition(_doc[next].id, step < 0 ? _doc[next].length : 0);
  }

  static bool _isHighSurrogate(int unit) => unit >= 0xD800 && unit <= 0xDBFF;

  static bool _isLowSurrogate(int unit) => unit >= 0xDC00 && unit <= 0xDFFF;

  // Whether the caret at `offset` of line `id` has another visual line above (`step` -1)
  // or below (1) it in the same line.
  bool hasVisualLine(int id, int offset, int step) {
    final render = _handles[id]?.render;
    if (render == null) return false;
    final caret = render.getLocalRectForCaret(TextPosition(offset: offset));
    final half = render.preferredLineHeight / 2;
    return step < 0 ? caret.top > half : caret.bottom < render.size.height - half;
  }

  // `from` moved a visual line up (`step` -1) or down, keeping its x: within its line, or
  // into the nearest text line that way; null at the page's first or last line.
  DocPosition? vertical(DocPosition from, int step) {
    final render = _handles[from.line]?.render;
    if (render != null) {
      final caret = render.getLocalRectForCaret(TextPosition(offset: from.offset));
      final x = _goalX ??= render.localToGlobal(caret.center).dx;
      if (hasVisualLine(from.line, from.offset, step)) {
        final y = step < 0
            ? caret.top - render.preferredLineHeight / 2
            : caret.bottom + render.preferredLineHeight / 2;
        final position = render.getPositionForPoint(
          Offset(x, render.localToGlobal(Offset(0, y)).dy),
        );
        return DocPosition(from.line, position.offset);
      }
    }
    final index = _doc.indexOf(from.line);
    final next = _doc.textLineFrom(index + step, step);
    if (next < 0) return null;
    final line = _doc[next];
    final target = _handles[line.id]?.render;
    final x = _goalX;
    if (target == null || x == null) return DocPosition(line.id, step < 0 ? line.length : 0);
    final edge = target.getLocalRectForCaret(TextPosition(offset: step < 0 ? line.length : 0));
    final position = target.getPositionForPoint(Offset(x, target.localToGlobal(edge.center).dy));
    return DocPosition(line.id, position.offset);
  }

  // Moves the caret to `to` keeping the x for further up and down moves.
  void moveCaret(DocPosition to) {
    final goal = _goalX;
    setSelection(DocSelection.collapsed(to));
    _goalX = goal;
    reveal(to.line);
  }

  void forgetGoal() => _goalX = null;

  void dispose() {
    for (final handle in _handles.values) {
      handle.dispose();
    }
    _handles.clear();
  }
}
