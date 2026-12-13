// The editor's state and its changes: the document's lines, the selection across them,
// and the undo log. Every change goes through `_commit`, which records it, brings the
// mounted rows' text and selection up to date, and rebuilds only rows whose shape changed.
import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'line_handle.dart';
import 'line_shape.dart';
import 'line_text_controller.dart';
import '../rust/api/app.dart';
import '../rust/api/review.dart';
import '../state/tabs_state.dart';
import '../ui/keys.dart';
import 'editor_backend.dart';
import 'inline_menu.dart';
import 'page_blocks.dart';
import 'review.dart';
import 'reveal_slide.dart';
import 'model/blocks.dart';
import 'model/folds.dart';
import 'model/table_ops.dart';
import 'model/document.dart';
import 'model/edits.dart';
import 'model/history.dart';
import 'model/inline.dart';
import 'model/line.dart';
import 'model/selection.dart';
import 'spell/spell_lines.dart';
import 'spell/speller.dart';

const _noSelection = TextSelection.collapsed(offset: -1);

class EditorController {
  EditorController({
    required EditorDocument document,
    required this.backend,
    required this.look,
    this.pagePath = '',
    this.onOpenPage,
    this.access = EditAccess.edit,
    this.above = const [],
    SpellSource? spelling,
    List<String> folded = const [],
    this.onFolded,
  }) : _doc = document,
       _folded = foldedLines(document, folded),
       _shapes = shapesOf(document, const {}, folded: foldedLines(document, folded)) {
    _foldsSaid = _foldKeys().join('\n');
    // Only pages that can be edited are checked.
    if (spelling != null && editable) _spell = SpellLines(this, spelling);
  }

  final EditorBackend backend;
  final InlineLook look;
  // Rows below lines a toggle or unfold shows slide down with them.
  final revealSlide = RevealSlide();
  // The page edited, whose side page links and embeds resolve on.
  final String pagePath;
  // Opens a linked page here or in a new tab, as the click asked.
  final void Function(String path, String title, OpenIn where)? onOpenPage;
  // What the page's role or share level allows: under Edit the document can't change,
  // though it can still be selected and copied (docs/06, "Can comment").
  final EditAccess access;
  // The pages of the embeds holding this one, outermost first; empty for the page itself.
  final List<String> above;
  // Told after every change to the document, for saving.
  VoidCallback? onEdited;
  // Scrolls line `index` into view when its row isn't built; set by the view.
  void Function(int index)? revealIndex;
  // Scrolls the page while a drag nears its top or bottom edge; null when it ends. Set by
  // the view.
  void Function(Offset? global)? edgeScroll;
  // Takes a paste that is a file (the clipboard's image, or an image file's path as
  // `text`); true when it did. Set by the page.
  Future<bool> Function(String? text)? pasteFile;
  // Takes an image a phone's keyboard inserts (pasted from its clipboard, or a GIF or
  // sticker); set by the page where it can be edited.
  void Function(KeyboardInsertedContent content)? insertContent;
  // Told the folded headings' keys after they change, to keep on the device.
  final void Function(List<String> keys)? onFolded;
  // Makes pages from the menus and blocks (the slash menu's Page, Create, Turn into page,
  // Move to); set by the page where it can be edited.
  PageBlocks? pages;
  // Asks for files to put in (the slash menu's File); set by the page.
  VoidCallback? chooseFiles;
  PageReview? _review;
  String? _hoveredThread;
  SpellLines? _spell;

  bool get editable => access == EditAccess.edit;

  // A page shown inside another's embed: read only, without handles or thread margins.
  bool get embedded => above.isNotEmpty;

  // The pages an embed in this one is held by, this one last, for loops and depth.
  List<String> get embedChain => [...above, pagePath];

  PageReview? get review => _review;

  // The page's review threads, whose marks restyle as the pointer moves over them.
  set review(PageReview? next) {
    _review?.hovered.removeListener(_hoverMoved);
    _review = next;
    next?.hovered.addListener(_hoverMoved);
  }

  EditorDocument _doc;
  List<LineShape> _shapes;
  // The indices of the lines that show, which alone the page's list builds rows for.
  late List<int> _shown = _shownOf(_shapes);
  // While a reveal or a row's growing slides the rows below: the lines it showed, which
  // fade in as their rows build, and the line whose rows below slide.
  Set<int> _sliding = const {};
  var _slideAfter = -1;
  final _history = History();
  final _handles = <int, LineHandle>{};
  // Bumped when lines come, go, move, show or hide, so the list rebuilds; and when the
  // whole document is replaced, so every row starts again.
  final layout = ValueNotifier(0);
  int generation = 0;
  DocSelection? _current;
  // The selection, and a count of changes, for the formatting toolbar; rows never listen.
  final selectionNotifier = ValueNotifier<DocSelection?>(null);
  final revision = ValueNotifier(0);
  // The row under the pointer, whose block handle shows.
  final hoveredLine = ValueNotifier<int?>(null);
  // Where a dragged block would land: before or after (`true`) a line.
  final dropAt = ValueNotifier<(int, bool)?>(null);
  // The slash or page-link menu open at the caret.
  final inlineMenu = ValueNotifier<InlineMenu?>(null);
  // The block menu, or another menu or editor floating over the page.
  final panel = ValueNotifier<EditorPanel?>(null);
  // Toggles shown open; closed as read (md-codec keeps no open state).
  final _open = Set<Frame>.identity();
  // The headings folded, by line, and their keys as last told.
  final Set<int> _folded;
  String _foldsSaid = '';
  // The whole blocks Esc selected: the first lines of the block it started at and of the
  // one Shift+Up and Down reached.
  (int, int)? _blocks;
  // Holds the focus while blocks are selected; the view puts it around the rows.
  late final blocksFocus = FocusNode(debugLabel: 'selected blocks')..addListener(_blocksFocusMoved);
  // A block just put in that opens for editing once its row is built.
  int? _editOnMount;
  int _version = 0;

  DocSelection? get _selection => _current;

  set _selection(DocSelection? next) {
    _current = next;
    selectionNotifier.value = next;
  }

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

  // The lines that show: not folded away or in a closed toggle.
  int get shownCount => _shown.length;

  // The index of the line at `position` among those that show.
  int shownLine(int position) => _shown[position];

  // Line `index`'s position among those that show; -1 while it's hidden.
  int shownPosition(int index) {
    var low = 0;
    var high = _shown.length;
    while (low < high) {
      final middle = (low + high) >> 1;
      if (_shown[middle] < index) {
        low = middle + 1;
      } else {
        high = middle;
      }
    }
    return low < _shown.length && _shown[low] == index ? low : -1;
  }

  static List<int> _shownOf(List<LineShape> shapes) => [
    for (final (at, shape) in shapes.indexed)
      if (!shape.hidden) at,
  ];

  LineHandle? handleOf(int id) => _handles[id];

  // The lines whose rows are built.
  Iterable<int> get mountedLines => _handles.keys;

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
    final blocks = _blockRange();
    handle.blockSelected.value = blocks != null && index >= blocks.$1 && index < blocks.$2;
    // A row built while a slide plays joins it: a line it showed fades in.
    if (revealSlide.active) {
      handle
        ..revealed = _sliding.contains(id)
        ..below = _slideAfter >= 0 && index > _slideAfter;
    }
    _handles[id] = handle;
    if (line.isText) _spell?.mounted(id);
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
    _dropBlocks();
    _unfoldAtCaret();
    _menuFollowsCaret();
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
    // A click in the page goes back to typing.
    _dropBlocks();
    if (now == _selection) return;
    final wasCrossLine = _selection?.isCrossLine ?? false;
    _selection = now;
    _goalX = null;
    _joinNextTyping = false;
    _menuFollowsCaret();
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
    // The trigger leaves the line, so there is no typed character for a menu to follow.
    if (inserted.isNotEmpty &&
        line.selection.isCollapsed &&
        inlineMenu.value == null &&
        _shortcut(index, after, inserted)) {
      return;
    }
    _trackMenu(line.lineId, prefix, inserted);
  }

  // Markdown just typed (`inserted`) at a paragraph's start, the caret `after` it, turned
  // into its block as an undo step of its own, so undo gives the typed trigger back. False
  // when none was.
  bool _shortcut(int index, DocSelection after, String inserted) {
    final edit = Edit(_doc);
    final caret = after.extent.offset;
    final line = _doc[index];
    final block = caret == line.length ? typedBlock(_doc, index) : null;
    if (block != null) {
      replaceText(edit, index, 0, caret, '', const []);
      final math = block['type'] == 'blockMath';
      final below = _insertBlock(edit, index, block, editing: math);
      _commit(edit, EditKind.other, after, DocSelection.collapsed(below), focus: !math);
      return true;
    }
    if (!inserted.endsWith(' ')) return false;
    final shortcut = markdownShortcut(edit, index, caret);
    if (shortcut == null) return false;
    _commit(edit, EditKind.other, after, DocSelection.collapsed(shortcut));
    return true;
  }

  // Puts block `node` in at line `index` (insertAtom); the caret's place on the line after
  // it. With `editing`, the block opens its own editor, taking the focus, once built.
  DocPosition _insertBlock(
    Edit edit,
    int index,
    Map<String, Object?> node, {
    required bool editing,
  }) {
    final id = insertAtom(edit, index, node);
    if (editing) _editOnMount = id;
    return DocPosition(_doc[_doc.indexOf(id) + 1].id, 0);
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
    bool focus = true,
  }) {
    if (edit.isEmpty || !editable) return;
    final done = Transaction(edit.steps, before, after, kind, DateTime.now());
    if (_joinNextTyping && kind == EditKind.typing) {
      _history.extendLast(done);
    } else {
      _history.record(done);
    }
    _joinNextTyping = false;
    _changed(edit.steps, after, typed: typed, focus: focus);
  }

  // After steps were applied (or taken back): the rows they touched show their lines, the
  // shapes are worked out again if any line's type, place or containers changed, and
  // `selection` is shown (and focused, unless a block's own editor takes the focus).
  void _changed(
    List<Step> steps,
    DocSelection selection, {
    LineTextController? typed,
    bool focus = true,
  }) {
    _version++;
    revision.value = _version;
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
            !mapEquals(was.attrs, now.attrs) ||
            !identical(was.node, now.node)) {
          reshaped = true;
        }
      }
    }
    _dropBlocks();
    if (_folded.isNotEmpty) {
      // A heading deleted, or no longer an H1–H3, unfolds its section.
      final before = _folded.length;
      _folded.removeWhere((id) {
        final at = _doc.indexOf(id);
        return at < 0 || !canFold(_doc, at);
      });
      reshaped = reshaped || _folded.length != before || _unfoldsAt(selection.extent.line);
    }
    if (reshaped && _reshape()) relisted = true;
    for (final id in touched) {
      final controller = _handles[id]?.controller;
      final index = _doc.indexOf(id);
      if (controller == null || index < 0) continue;
      _spell?.edited(id);
      if (identical(controller, typed)) continue;
      controller.show(_doc[index].inline, _sliceFor(index));
    }
    if (relisted) layout.value++;
    _applySelection(focus: focus);
    if (_folded.isNotEmpty || _foldsSaid.isNotEmpty) _tellFolds();
    onEdited?.call();
  }

  // Works the shapes out again and hands each built row its own, for a change that
  // isn't to the document (a toggle opened or closed). With `reveal`, the lines shown fade
  // in as their rows build, and the rows below slide down. True when the lines that show
  // changed, so the list must rebuild.
  bool _reshape({bool reveal = false}) {
    final before = _shapes;
    _shapes = shapesOf(_doc, _open, folded: _folded);
    final shown = _shownOf(_shapes);
    final relisted = !listEquals(shown, _shown);
    _shown = shown;
    // The last line shown; the rows after it slide down as the shown lines take room.
    var last = -1;
    final revealed = <int>{};
    if (reveal) {
      for (var at = 0; at < _shapes.length && at < before.length; at++) {
        if (before[at].hidden && !_shapes[at].hidden) {
          last = at;
          revealed.add(_doc[at].id);
        }
      }
    }
    for (final handle in _handles.values) {
      final index = _doc.indexOf(handle.lineId);
      if (index < 0) continue;
      final next = _shapes[index];
      final was = handle.shape.value;
      if (was.hidden != next.hidden) handle.revealed = reveal && !next.hidden;
      handle.below = last >= 0 && index > last;
      handle.shape.value = next;
    }
    if (last >= 0) {
      _sliding = revealed;
      _slideAfter = last;
      revealSlide.start(shown: revealed);
    }
    return relisted;
  }

  // A row about to grow in place from `from` pixels tall: the rows below slide down as it
  // takes room.
  void growRow(int lineId, double from) {
    final at = _doc.indexOf(lineId);
    if (at < 0) return;
    for (final handle in _handles.values) {
      handle.below = _doc.indexOf(handle.lineId) > at;
    }
    _sliding = const {};
    _slideAfter = at;
    revealSlide.start(grown: lineId, from: from);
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
    // In an empty last line of a toggle's body, out of the toggle, if the body keeps a line.
    final body = line.path.length - 1;
    if (line.text.isEmpty &&
        body >= 1 &&
        line.path[body].isToggleBody &&
        !startsFrame(_doc, at, body) &&
        frameEnd(_doc, at, body) == at + 1) {
      edit.set(at, line.withPath(line.path.sublist(0, body - 1)));
      return DocPosition(line.id, 0);
    }
    // Enter in a summary goes into the toggle's body, so it opens.
    if (line.isSummary) _open.add(line.path.last);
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

  // Bold, italic, underline, code or strike on the selection; with none, on what is typed next.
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

  DocSelection get _here => _selection ?? DocSelection.collapsed(DocPosition(_doc[0].id, 0));

  // Ticks or unticks the task whose item is `item`.
  void toggleTask(Frame item) {
    final edit = Edit(_doc);
    setChecked(edit, item, item.attrs?['checked'] != true);
    _commit(edit, EditKind.other, _here, _here);
  }

  // Gives container `frame` (a callout's kind and title) new attributes, as a new frame
  // in its lines' paths; that frame, or null when no line holds `frame`.
  Frame? setFrameAttrs(Frame frame, Map<String, Object?> attrs) {
    final edit = Edit(_doc);
    final replaced = replaceFrame(edit, frame, Frame(frame.type, attrs));
    _commit(edit, EditKind.other, _here, _here, focus: false);
    return replaced;
  }

  // ---- Toggles ----

  bool isOpen(Frame toggle) => _open.contains(toggle);

  // Opens or closes a toggle; its body's rows show or hide, and the list relists.
  void toggleOpen(Frame toggle) {
    if (!_open.remove(toggle)) _open.add(toggle);
    if (_reshape(reveal: true)) layout.value++;
  }

  // ---- Heading folds ----

  bool isFolded(int lineId) => _folded.contains(lineId);

  // Folds or unfolds heading `lineId`; its section's rows hide or show, and the list
  // relists. Folding moves a caret in the section to the heading's end.
  void toggleFold(int lineId) {
    final index = _doc.indexOf(lineId);
    if (index < 0 || !canFold(_doc, index)) return;
    if (!_folded.remove(lineId)) {
      _folded.add(lineId);
      final caret = _selection?.extent.line;
      if (caret != null && _inSection(index, _doc.indexOf(caret))) {
        setSelection(DocSelection.collapsed(DocPosition(lineId, _doc[index].length)), focus: false);
      }
    }
    if (_reshape(reveal: true)) layout.value++;
    _tellFolds();
  }

  // Delete at the end of a folded heading shows its section, rather than joining a line
  // that can't be seen; false when `lineId` isn't folded.
  bool unfoldAtEnd(int lineId) {
    if (!_folded.contains(lineId)) return false;
    toggleFold(lineId);
    return true;
  }

  bool _inSection(int heading, int at) =>
      heading >= 0 && at > heading && at < sectionEnd(_doc, heading);

  // Unfolds the sections holding line `lineId`; whether any did.
  bool _unfoldsAt(int lineId) {
    final at = _doc.indexOf(lineId);
    if (_folded.isEmpty || at < 0) return false;
    final reached = [
      for (final id in _folded)
        if (_inSection(_doc.indexOf(id), at)) id,
    ];
    _folded.removeAll(reached);
    return reached.isNotEmpty;
  }

  // A caret put in a folded section (a jump, an undo) shows the section.
  void _unfoldAtCaret() {
    final at = _selection?.extent.line;
    if (at == null || !_unfoldsAt(at)) return;
    if (_reshape()) layout.value++;
    _tellFolds();
  }

  // The folded headings' keys, in page order.
  List<String> _foldKeys() {
    if (_folded.isEmpty) return const [];
    return [
      for (final MapEntry(:key, :value) in headingKeys(_doc).entries)
        if (_folded.contains(key)) value,
    ];
  }

  void _tellFolds() {
    final keys = _foldKeys();
    final said = keys.join('\n');
    if (said == _foldsSaid) return;
    _foldsSaid = said;
    onFolded?.call(keys);
  }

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

  // Esc: the block holding the caret is selected whole; false with no caret.
  bool selectBlock() {
    final at = _selection == null ? -1 : _doc.indexOf(_selection!.extent.line);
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

  // Enter: back to typing, at the end of the last block reached.
  void typeAfterBlocks() {
    final blocks = _blocks;
    final head = blocks == null ? -1 : _doc.indexOf(blocks.$2);
    if (head < 0) return;
    final line = _doc.textLineFrom(_spanOf(head).$2 - 1, -1);
    if (line < 0) return clearBlocks();
    setSelection(DocSelection.collapsed(DocPosition(_doc[line].id, _doc[line].length)));
  }

  // Esc again, or another key: back to typing where the caret was.
  void clearBlocks() {
    if (_blocks == null) return;
    _dropBlocks();
    _applySelection(focus: true);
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
    if (!blocksFocus.hasFocus) _dropBlocks();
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

  // Sets code line `lineId`'s language; null for none.
  void setLanguage(int lineId, String? language) {
    final index = _doc.indexOf(lineId);
    if (index < 0 || _doc[index].kind != LineKind.code) return;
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
  // links are taken.
  bool setLink(String href) {
    final range = _range();
    final selection = _selection;
    if (range == null || selection == null || _collapsed(range)) return false;
    final url = href.trim();
    final scheme = Uri.tryParse(url)?.scheme.toLowerCase();
    if (url.isNotEmpty && !const {'http', 'https', 'mailto'}.contains(scheme)) return false;
    final edit = Edit(_doc);
    // Any link on it goes first (markRange takes a mark off text that all has it).
    if (_hasMark(range, 'link')) markRange(edit, range, const Mark('link'));
    if (url.isNotEmpty) markRange(edit, range, Mark('link', {'href': url}));
    _commit(edit, EditKind.other, selection, selection);
    return true;
  }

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

  // ---- Floating menus ----

  void openPanel(EditorPanel next) {
    if (!editable) return;
    closeMenu();
    panel.value = next;
  }

  // Closes the panel open and gives the caret its focus back.
  void closePanel() {
    if (panel.value == null) return;
    panel.value = null;
    final at = _selection?.extent;
    if (at != null) _focus(at.line);
  }

  void closeMenu() => inlineMenu.value = null;

  // Opens the slash menu at the caret as typing `/` there does, a space first mid-word: the
  // phone keyboard bar's `+`. False where no menu can open (code, a selection, read-only).
  bool openSlashMenu() {
    final selection = _selection;
    if (!editable || selection == null || !selection.isCollapsed) return false;
    final at = selection.extent;
    final line = _doc.byId(at.line);
    if (line == null || line.kind == LineKind.code || line.kind == LineKind.atom) return false;
    final spaced = at.offset == 0 || line.text.codeUnitAt(at.offset - 1) == 0x20;
    if (!insertText(spaced ? '/' : ' /')) return false;
    inlineMenu.value = InlineMenu(
      kind: MenuKind.slash,
      lineId: at.line,
      start: at.offset + (spaced ? 0 : 1),
      trigger: '/',
      left: _slashLeft(at.line),
    );
    return true;
  }

  // The slash items line `lineId` doesn't offer: Due date off a to-do's own line, Page and
  // File where the page makes none.
  Set<SlashAction> _slashLeft(int lineId) {
    final index = _doc.indexOf(lineId);
    final line = _doc[index];
    final depth = line.itemDepth;
    final onTask =
        depth >= 1 && line.path[depth - 1].type == 'taskList' && startsFrame(_doc, index, depth);
    return {
      if (!onTask) SlashAction.dueDate,
      if (pages == null) SlashAction.page,
      if (chooseFiles == null) SlashAction.file,
    };
  }

  // After typing `inserted` at `prefix` in line `lineId`: a `/` at a line's start or after
  // a space opens the slash menu, `[[` or `@` the page-link menu; an open menu follows
  // what is typed after its trigger.
  void _trackMenu(int lineId, int prefix, String inserted) {
    final line = _doc.byId(lineId);
    if (line == null) return;
    final text = line.text;
    if (inlineMenu.value != null) {
      _menuFollowsCaret();
      return;
    }
    // The line may hold less than was typed (stray atom characters dropped).
    if (line.kind == LineKind.code || inserted.length != 1 || prefix >= text.length) return;
    final spaced = prefix == 0 || text.codeUnitAt(prefix - 1) == 0x20;
    InlineMenu open(MenuKind kind, int start, String trigger) => InlineMenu(
      kind: kind,
      lineId: lineId,
      start: start,
      trigger: trigger,
      left: kind == MenuKind.slash ? _slashLeft(lineId) : const {},
    );
    final menu = switch (inserted) {
      '/' when spaced => open(MenuKind.slash, prefix, '/'),
      '@' when spaced => open(MenuKind.link, prefix, '@'),
      '[' when prefix > 1 && text.substring(prefix - 2, prefix) == '![' => open(
        MenuKind.link,
        prefix - 2,
        embedTrigger,
      ),
      '[' when prefix > 0 && text.codeUnitAt(prefix - 1) == 0x5B => open(
        MenuKind.link,
        prefix - 1,
        '[[',
      ),
      _ => null,
    };
    if (menu == null) return;
    inlineMenu.value = menu;
    if (menu.kind == MenuKind.link) _searchLinks(menu);
  }

  // The open menu takes the text from its trigger to the caret as its query, and closes
  // when the caret leaves it or the trigger is gone.
  void _menuFollowsCaret() {
    final menu = inlineMenu.value;
    if (menu == null) return;
    final selection = _selection;
    final line = _doc.byId(menu.lineId);
    final open = menu.start + menu.trigger.length;
    if (line == null ||
        selection == null ||
        !selection.isCollapsed ||
        selection.extent.line != menu.lineId ||
        selection.extent.offset < open ||
        line.text.length < open ||
        line.text.substring(menu.start, open) != menu.trigger) {
      closeMenu();
      return;
    }
    final query = line.text.substring(open, selection.extent.offset);
    if (query.contains('\n') || query.length > 48 || query.startsWith(' ')) {
      closeMenu();
      return;
    }
    if (query == menu.query) return;
    final next = menu.copyWith(query: query, index: 0);
    inlineMenu.value = next;
    if (next.kind == MenuKind.link) _searchLinks(next);
  }

  Future<void> _searchLinks(InlineMenu menu) async {
    final query = menu.query.trim();
    final hits = query.isEmpty ? const <SearchHit>[] : await backend.search(query);
    final now = inlineMenu.value;
    if (now == null || now.lineId != menu.lineId || now.query != menu.query) return;
    final shown = [
      for (final hit in hits)
        if (hit.path != pagePath) hit,
    ].take(8).toList();
    // Create, for a title no page found has; not for an embed.
    final named = shown.any((hit) => hit.title.toLowerCase() == query.toLowerCase());
    inlineMenu.value = now.copyWith(
      hits: shown,
      creates: pages != null && !menu.embeds && query.isNotEmpty && !named,
    );
  }

  // Arrow keys in an open menu.
  void moveMenu(int step) {
    final menu = inlineMenu.value;
    if (menu == null || menu.count == 0) return;
    inlineMenu.value = menu.copyWith(index: (menu.index + step) % menu.count);
  }

  void highlightMenu(int index) {
    final menu = inlineMenu.value;
    if (menu != null && index != menu.index) inlineMenu.value = menu.copyWith(index: index);
  }

  // Enter in an open menu: runs its highlighted entry; false when it has none.
  bool runMenu([int? index]) {
    final menu = inlineMenu.value;
    if (menu == null) return false;
    final at = index ?? menu.index;
    if (at >= menu.count) return false;
    closeMenu();
    return switch (menu.kind) {
      MenuKind.slash => _runSlash(menu, menu.items[at]),
      MenuKind.link when at < menu.hits.length => _linkPage(menu, menu.hits[at].path),
      MenuKind.link => _createLinked(menu),
    };
  }

  // Create in a page-link menu: a sub-page titled as typed, linked where it was typed.
  bool _createLinked(InlineMenu menu) {
    final pages = this.pages;
    if (pages == null) return false;
    unawaited(pages.createLinked(menu.query.trim(), (path) => linkAt(menu, path)));
    return true;
  }

  // The trigger and query of `menu` made a link to page `path`, once it is made; nothing
  // when the line changed meanwhile.
  void linkAt(InlineMenu menu, String path) {
    final line = _doc.byId(menu.lineId);
    final typed = menu.trigger + menu.query;
    if (line == null || line.text.length < menu.end) return;
    if (line.text.substring(menu.start, menu.end) != typed) return;
    _linkPage(menu, path);
  }

  // A link to page `path` on its own line at line `lineId`: that line when it is empty,
  // else a new one after it (the slash menu's Page).
  void linkOnOwnLine(int lineId, String path) {
    final index = _doc.indexOf(lineId);
    if (index < 0 || !editable) return;
    final line = _doc[index];
    final edit = Edit(_doc);
    var at = line.id;
    if (line.isText && line.text.isEmpty) {
      edit.set(index, line.copyWith(inline: _linkTo(path)));
    } else {
      final added = _doc.newLine(LineKind.paragraph, line.path, inline: _linkTo(path));
      edit.splice(index + 1, 0, [added]);
      at = added.id;
    }
    _commit(edit, EditKind.other, _here, DocSelection.collapsed(DocPosition(at, 1)), focus: false);
  }

  // A wikilink to page `path`, as one atom.
  static Inline _linkTo(String path) => Inline([
    InlineRun(atomChar, const [], {
      'type': 'wikilink',
      'attrs': {'target': linkTarget(path), 'alias': null},
    }),
  ]);

  // The trigger and query typed are taken out, then the item's block goes in.
  bool _runSlash(InlineMenu menu, SlashItem item) {
    final index = _doc.indexOf(menu.lineId);
    if (index < 0) return false;
    final before = _here;
    final edit = Edit(_doc);
    final line = _doc[index];
    replaceText(edit, index, menu.start, menu.end.clamp(menu.start, line.length), '', const []);
    var focus = true;
    DocPosition caret = DocPosition(line.id, menu.start);
    void atom(Map<String, Object?> node, {bool editing = true}) {
      caret = _insertBlock(edit, index, node, editing: editing);
      focus = !editing;
    }

    switch (item.action) {
      case SlashAction.turnInto:
        caret = turnInto(edit, index, item.type!, menu.start) ?? caret;
        if (item.type == BlockType.toggle) _open.add(_doc[index].path.last);
      case SlashAction.divider:
        atom(const {'type': 'horizontalRule'}, editing: false);
      case SlashAction.math:
        atom(const {
          'type': 'blockMath',
          'attrs': {'latex': ''},
        });
      case SlashAction.mermaid:
        atom(const {
          'type': 'codeBlock',
          'attrs': {'language': 'mermaid'},
          'content': [
            {'type': 'text', 'text': 'flowchart TD\n  A[Start] --> B[End]'},
          ],
        });
      case SlashAction.table:
        atom(newTable(3, 3));
      case SlashAction.pageLink || SlashAction.pageEmbed:
        replaceText(
          edit,
          index,
          menu.start,
          menu.start,
          _linkTrigger(item),
          _doc[index].inline.marksAt(menu.start),
        );
        caret = DocPosition(line.id, menu.start + _linkTrigger(item).length);
      case SlashAction.page || SlashAction.file:
        break;
      case SlashAction.dueDate:
        final (from, to) = _dueDate(edit, index, menu.start);
        _commit(edit, EditKind.other, before, DocSelection(from, to));
        return true;
    }
    _commit(edit, EditKind.other, before, DocSelection.collapsed(caret), focus: focus);
    if (item.action == SlashAction.page) unawaited(pages?.newSubPage(line.id));
    if (item.action == SlashAction.file) chooseFiles?.call();
    if (item.action case SlashAction.pageLink || SlashAction.pageEmbed) {
      final open = InlineMenu(
        kind: MenuKind.link,
        lineId: line.id,
        start: menu.start,
        trigger: _linkTrigger(item),
      );
      inlineMenu.value = open;
    }
    return true;
  }

  // Today's `📅 date` put in at `offset` of to-do line `index`, spaced from the text around
  // it, as the Calendar reads a due date; where the date is, to type over. A line with a
  // due date already gets no second one: that date is where.
  (DocPosition, DocPosition) _dueDate(Edit edit, int index, int offset) {
    const mark = '📅 ';
    const length = 10;
    final line = _doc[index];
    final text = line.text;
    final dated = RegExp(r'📅\s*\d{4}-\d{2}-\d{2}(?=\s|$)').allMatches(text).lastOrNull;
    if (dated != null) {
      return (DocPosition(line.id, dated.end - length), DocPosition(line.id, dated.end));
    }
    bool spaced(int at) => at < 0 || at >= text.length || text[at].trim().isEmpty;
    final lead = spaced(offset - 1) ? '' : ' ';
    final trail = spaced(offset) ? '' : ' ';
    final today = DateTime.now().toIso8601String().substring(0, length);
    replaceText(edit, index, offset, offset, '$lead$mark$today$trail', const []);
    final start = offset + lead.length + mark.length;
    return (DocPosition(line.id, start), DocPosition(line.id, start + length));
  }

  static String _linkTrigger(SlashItem item) =>
      item.action == SlashAction.pageEmbed ? embedTrigger : '[[';

  // The trigger and query typed become a link to `hit`, or, typed as `![[`, an embed of
  // it on its own line: `![[page]]` in the file.
  bool _linkPage(InlineMenu menu, String path) {
    final index = _doc.indexOf(menu.lineId);
    if (index < 0) return false;
    final line = _doc[index];
    final target = linkTarget(path);
    if (menu.embeds) {
      final before = _here;
      final edit = Edit(_doc);
      replaceText(edit, index, menu.start, menu.end.clamp(menu.start, line.length), '', const []);
      final caret = _insertBlock(edit, index, {
        'type': 'fileEmbed',
        'attrs': {'src': target, 'name': null},
      }, editing: false);
      _commit(edit, EditKind.other, before, DocSelection.collapsed(caret));
      return true;
    }
    final end = menu.end.clamp(menu.start, line.length);
    final edit = Edit(_doc)
      ..set(index, line.copyWith(inline: line.inline.splice(menu.start, end, _linkTo(path))));
    _commit(
      edit,
      EditKind.other,
      _here,
      DocSelection.collapsed(DocPosition(line.id, menu.start + 1)),
    );
    return true;
  }

  // Shows `next` (the note as another app or a merge left it) in place of the document,
  // the caret kept at the same line and offset as far as they still exist. Not undoable.
  void replaceDocument(EditorDocument next) {
    final range = _range();
    // Folds stay on their headings by key.
    final folds = _foldKeys();
    _doc = next;
    _open.clear();
    _folded
      ..clear()
      ..addAll(foldedLines(next, folds));
    _blocks = null;
    closeMenu();
    panel.value = null;
    _shapes = shapesOf(next, _open, folded: _folded);
    _shown = _shownOf(_shapes);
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
      final markdown = backend.markdownOf(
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
    return backend.markdownOf(jsonEncode({'type': 'doc', 'content': nodesOf(lines)}));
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
    if (!editable) return;
    final text = (await Clipboard.getData(Clipboard.kTextPlain))?.text;
    if (await pasteFile?.call(text) ?? false) return;
    if (text == null || text.isEmpty) return;
    _edit((edit, range) {
      final caret = _collapsed(range) ? null : deleteRange(edit, range);
      final at = caret == null ? range.startLine : _doc.indexOf(caret.line);
      final offset = caret?.offset ?? range.startOffset;
      final line = _doc[at];
      if (line.kind == LineKind.code) return replaceText(edit, at, offset, offset, text, const []);
      final pasted = EditorDocument.fromJson(
        (jsonDecode(backend.docOf(text)) as Map).cast<String, Object?>(),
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

  // The selected text of one paragraph-like line, a thread's passage; null otherwise.
  String? selectedPassage() {
    final range = _range();
    if (range == null || _collapsed(range) || range.startLine != range.endLine) return null;
    final line = _doc[range.startLine];
    if (!line.isText || line.kind == LineKind.code) return null;
    return line.inline.slice(range.startOffset, range.endOffset).text.replaceAll(atomChar, '');
  }

  // The page through the top-level block holding the caret, as a document's JSON, for a
  // file put in after that block; null with no caret.
  String? jsonThroughCaret() {
    final range = _range();
    if (range == null) return null;
    var end = range.endLine + 1;
    final top = _doc[range.endLine].path.firstOrNull;
    while (top != null && end < _doc.length && identical(_doc[end].path.firstOrNull, top)) {
      end++;
    }
    return jsonEncode({'type': 'doc', 'content': nodesOf(_doc.lines.sublist(0, end))});
  }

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

  // Only the lines holding the thread hovered before or now restyle.
  void _hoverMoved() {
    final now = _review?.hovered.value;
    final ids = {?_hoveredThread, ?now};
    _hoveredThread = now;
    for (final handle in _handles.values) {
      final line = handle.controller;
      if (line != null && marksAny(line.committed, ids)) line.restyle();
    }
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

  void dragEnded() => _dragAnchor = null;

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
    final next = _shownTextLineFrom(index + step, step);
    if (next < 0) return null;
    return DocPosition(_doc[next].id, step < 0 ? _doc[next].length : 0);
  }

  // The nearest text line from `index` going `step`, past those in closed toggles.
  int _shownTextLineFrom(int index, int step) {
    for (
      var at = _doc.textLineFrom(index, step);
      at >= 0;
      at = _doc.textLineFrom(at + step, step)
    ) {
      if (!_shapes[at].hidden) return at;
    }
    return -1;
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
    final next = _shownTextLineFrom(index + step, step);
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
    review = null;
    _spell?.dispose();
    for (final handle in _handles.values) {
      handle.dispose();
    }
    _handles.clear();
    for (final notifier in [selectionNotifier, revision, hoveredLine, dropAt, inlineMenu, panel]) {
      notifier.dispose();
    }
    blocksFocus.dispose();
    revealSlide.dispose();
  }
}
