// The editor's state and its changes: the document's lines, the selection across them,
// and the undo log. Every change goes through `_commit`, which records it, brings the
// mounted rows' text and selection up to date, and rebuilds only rows whose shape changed.
// What builds on that (blocks, menus, clipboard and the rest) is in the extensions of its
// parts, which share its private state; importing this file brings them.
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
import '../state/sub_pages.dart';
import '../state/tabs_state.dart';
import '../ui/keys.dart';
import '../ui/kit/key_areas.dart';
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
import 'model/linked_pages.dart';
import 'model/selection.dart';
import 'spell/spell_lines.dart';
import 'spell/speller.dart';
import 'web_images.dart';

part 'editor_blocks.dart';
part 'editor_caret.dart';
part 'editor_clipboard.dart';
part 'editor_inline.dart';
part 'editor_menus.dart';
part 'editor_threads_spelling.dart';

const _noSelection = TextSelection.collapsed(offset: -1);

// A heading as the page's outline lists it: its line, level (1 for H1) and words.
typedef OutlineHeading = ({int id, int level, String text});

// A page and the indexes of its lines that show.
typedef ShownLines = ({EditorDocument doc, List<int> lines});

bool _collapsed(OrderedRange range) =>
    range.startLine == range.endLine && range.startOffset == range.endOffset;

class EditorController {
  EditorController({
    required EditorDocument document,
    required this.backend,
    required this.look,
    this.pagePath = '',
    this.onOpenPage,
    this.onOpenWebLink,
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
  // Opens a web or mail link outside the app.
  final void Function(String url)? onOpenWebLink;
  // What the page's role or share level allows: under Edit the document can't change,
  // though it can still be selected and copied (docs/06, "Can comment").
  final EditAccess access;
  // The pages of the embeds holding this one, outermost first; empty for the page itself.
  final List<String> above;
  // Told after every change to the document, for saving.
  VoidCallback? onEdited;
  // Told after a change to a line that leaves none of its text composing.
  VoidCallback? onComposed;
  // Scrolls line `index` into view when its row isn't built; set by the view.
  void Function(int index)? revealIndex;
  // Scrolls the page while a drag nears its top or bottom edge; null when it ends. Set by
  // the view.
  void Function(Offset? global)? edgeScroll;
  // Moves the focus out of the page's lines, to the control after or before them; set by the
  // view.
  void Function({required bool backward})? focusPastText;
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
  // The page's web images, set by the page; none in a page embedded in another.
  WebImages? webImages;
  // The page's own sub-pages, whose links alone on a line show as rows; set by the page.
  SubPages? subPages;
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
    _review?.threads.removeListener(_threadsChanged);
    _review = next;
    next?.hovered.addListener(_hoverMoved);
    next?.threads.addListener(_threadsChanged);
  }

  // Only the lines holding a thread restyle.
  void _threadsChanged() {
    for (final handle in _handles.values) {
      final line = handle.controller;
      if (line != null && threadsIn(line.committed).isNotEmpty) line.restyle();
    }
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
  // A page search can answer after this.
  var _disposed = false;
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
  late final blocksFocus = ResumingFocusNode(debugLabel: 'selected blocks', resume: resumeText)
    ..addListener(_blocksFocusMoved);
  // The blocks selected as the focus left the page, for when F6 brings it back.
  (int, int)? _blocksLeft;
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

  // The page before a click put its sub-pages in as links, and the version that made.
  ({int version, String json})? _unplaced;

  // The page as a save writes it: without links a click put in, until something else changes.
  String get jsonToSave => switch (_unplaced) {
    (:final version, :final json) when version == _version => json,
    _ => toJsonString(),
  };

  // Links a click put in are saved from now on; false when there are none left out.
  bool keepPlaced() {
    final leftOut = _unplaced?.version == _version;
    _unplaced = null;
    return leftOut;
  }

  int get lineCount => _doc.length;

  int idAt(int index) => _doc[index].id;

  Line lineAt(int index) => _doc[index];

  // The lines that show: not folded away or in a closed toggle.
  ShownLines get shownLines => (doc: _doc, lines: _shown);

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

  // The lines whose text an input method composes, not in the document yet.
  Iterable<LineTextController> get _composingLines => _handles.values
      .map((handle) => handle.controller)
      .nonNulls
      .where((line) => line.composing && line.text != line.committed.text);

  bool get composing => _composingLines.isNotEmpty;

  // Takes in the text being composed as it is, as the focus leaving does.
  void endComposing() {
    for (final line in _composingLines.toList()) {
      line.clearComposing();
    }
  }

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
    if (identical(_handles[handle.lineId], handle)) {
      _handles.remove(handle.lineId);
      if (handle.controller case final line?) _keepComposed(line);
    }
    handle.dispose();
  }

  // Takes in what `line` still composed as its row goes. The tree is locked then, so no
  // widget is told.
  void _keepComposed(LineTextController line) {
    final index = _doc.indexOf(line.lineId);
    if (index < 0 || !editable || line.text == line.committed.text) return;
    final edit = Edit(_doc);
    _putTyped(edit, line, index, line.text);
    final after = DocSelection.inLine(line.lineId, line.selection);
    _history.record(
      Transaction(edit.steps, _selection ?? after, after, EditKind.typing, DateTime.now()),
    );
    _version++;
    onEdited?.call();
    onComposed?.call();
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
    if (next.text == line.committed.text) {
      _selectedInLine(line, next.selection);
    } else if (line.composing) {
      return;
    } else if (_selection?.isCrossLine ?? false) {
      _typeOverLines(line, next);
    } else {
      _typed(line, index, before, next);
    }
    onComposed?.call();
  }

  // EditableText moved the selection in one line.
  void _selectedInLine(LineTextController line, TextSelection next) {
    if (!next.isValid) return;
    final now = DocSelection.inLine(line.lineId, next);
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
    final edit = Edit(_doc);
    final (prefix, inserted) = _putTyped(edit, line, index, next.text);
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

  // Puts `now`, the text `line` shows, into the document at line `index`; the offset it
  // changed from and the text put in there.
  (int, String) _putTyped(Edit edit, LineTextController line, int index, String now) {
    final old = line.committed.text;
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
    replaceText(edit, index, prefix, old.length - suffix, inserted, marks);
    final changed = _doc[index].inline;
    if (changed.text == now) {
      line.commit(changed);
    } else {
      // Stray atom characters were dropped: the caret follows what was kept.
      line.show(changed, TextSelection.collapsed(offset: changed.length - suffix));
    }
    return (prefix, inserted);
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

  // ---- Outline ----

  // The page's headings with words, in order, for its outline; those in list items left out.
  List<OutlineHeading> headings() => [
    for (var at = 0; at < _doc.length; at++)
      if (_doc[at] case final line
          when line.kind == LineKind.heading &&
              line.itemDepth < 0 &&
              line.text.replaceAll(atomChar, '').trim().isNotEmpty)
        (id: line.id, level: line.level, text: line.text.replaceAll(atomChar, '').trim()),
  ];

  // Puts the caret at the end of heading `id` and scrolls it to the top, its section shown:
  // the folds and closed toggles around it open, and so does its own fold.
  void jumpToHeading(int id) {
    final index = _doc.indexOf(id);
    if (index < 0) return;
    final line = _doc[index];
    if (_folded.contains(id)) toggleFold(id);
    final closed = [
      for (final frame in line.path)
        if (frame.isToggle && !_open.contains(frame)) frame,
    ];
    if (closed.isNotEmpty) {
      _open.addAll(closed);
      if (_reshape(reveal: true)) layout.value++;
    }
    setSelection(DocSelection.collapsed(DocPosition(id, line.length)));
    // A row not built yet was scrolled to as the focus asked for it.
    final row = _handles[id]?.editableKey.currentContext;
    if (row != null) Scrollable.ensureVisible(row);
  }

  // Shows `next` (the note as another app or a merge left it) in place of the document,
  // the caret kept at the same line and offset as far as they still exist. Not undoable. An
  // open link box stays, with what is typed in it, over the same text where that still is.
  void replaceDocument(EditorDocument next) {
    final range = _range();
    final linking = panel.value is LinkPanel;
    final moved = range == null ? null : MovedLines(_doc, next);
    final linked = linking ? moved?.selectionOf(range!) : null;
    // Folds stay on their headings by key.
    final folds = _foldKeys();
    _doc = next;
    _open.clear();
    _folded
      ..clear()
      ..addAll(foldedLines(next, folds));
    _blocks = null;
    closeMenu();
    if (!linking) panel.value = null;
    _shapes = shapesOf(next, _open, folded: _folded);
    _shown = _shownOf(_shapes);
    _history.clear();
    _version++;
    generation++;
    _pendingMarks = null;
    if (range != null) {
      // Lines put in above it move the caret with its line, and don't scroll to another.
      final at =
          moved!.startOf(range.startLine, range.startLine) ??
          range.startLine.clamp(0, next.length - 1);
      final line = next.textLineFrom(at, 1) >= 0
          ? next.textLineFrom(at, 1)
          : next.textLineFrom(at, -1);
      _selection = line < 0
          ? null
          : linked ??
                DocSelection.collapsed(
                  DocPosition(next[line].id, range.startOffset.clamp(0, next[line].length)),
                );
      if (_selection != null && !linking) _focusOnMount = _selection!.base.line;
    }
    layout.value++;
  }

  void dispose() {
    _disposed = true;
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
