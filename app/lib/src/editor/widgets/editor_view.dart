// The editor: the page's lines in a lazy list at the note's width, under a header (the
// title and properties) and over a footer (the pages linking to it), with its menus, toolbar and review threads floating over it. Rows
// are kept per line, so a change that adds or moves lines rebuilds only the rows it touched.
// A drag near the top or bottom edge scrolls the page; files dropped on it go in.
import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

import '../../ui/kit/app_icons.dart';
import '../../ui/layout.dart';
import '../../ui/kit/app_progress.dart';
import '../../ui/kit/focus_area.dart';
import '../../ui/kit/motion.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/selector.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import '../editor_keys.dart';
import '../file_import.dart';
import '../model/selection.dart';
import '../review.dart';
import 'block_handle.dart';
import 'editor_overlay.dart';
import 'inline_look.dart';
import 'keep_place.dart';
import 'keyboard_bar.dart';
import 'line_row.dart';
import 'row_heights.dart';
import 'thread_margin.dart';
import 'threads_panel.dart';

// How near an edge a drag starts the page scrolling, and its fastest step per frame.
const _edge = 56.0;
// A phone's margin above the header's save line; elsewhere the page's header bar is there.
const _phoneTop = 36.0;
const _fastest = 18.0;
// The space kept under the last line, where a click starts a new one.
const _belowLines = 120.0;

class EditorView extends StatefulWidget {
  const EditorView({
    super.key,
    required this.editor,
    required this.header,
    this.underLines,
    this.footer,
    this.files,
  });

  final EditorController editor;
  final Widget header;
  // Right under the last line (the sub-pages it doesn't link), over the space a click lands in.
  final Widget? underLines;
  // Below the page's lines (Linked from), built once it scrolls near.
  final Widget? footer;
  // Takes files dropped on the page; none where it can't be edited.
  final FileImport? files;

  @override
  State<EditorView> createState() => _EditorViewState();
}

class _EditorViewState extends State<EditorView> {
  final _scroll = ScrollController();
  // Whether the page stands beside the comments, told once its lines have moved.
  final _beside = ValueNotifier(false);
  late final _moves = Listenable.merge([_scroll, _beside]);
  final _rows = <int, Widget>{};
  final _heights = RowHeights();
  // The last item of the page's list.
  final _end = GlobalKey();
  var _generation = 0;
  // The lines the rows were last built from.
  late ShownLines _built = _editor.shownLines;
  Timer? _edgeTimer;
  Offset? _pointer;

  EditorController get _editor => widget.editor;

  @override
  void initState() {
    super.initState();
    _editor
      ..revealIndex = _reveal
      ..edgeScroll = _edgeScroll
      ..focusPastText = _focusPastText
      ..keyHandler = (handle, event) => editorKey(_editor, handle, event);
  }

  @override
  void dispose() {
    _edgeTimer?.cancel();
    _editor.edgeScroll = null;
    _beside.dispose();
    _scroll.dispose();
    super.dispose();
  }

  // Scrolls near line `index`, whose row isn't built, then to it once it is.
  void _reveal(int index) {
    final shown = _editor.shownPosition(index);
    if (!_scroll.hasClients || shown < 0) return;
    final position = _scroll.position;
    final perLine =
        (position.maxScrollExtent + position.viewportDimension) / (_editor.shownCount + 1);
    _scroll.jumpTo((shown * perLine).clamp(0.0, position.maxScrollExtent));
    final id = _editor.idAt(index);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _editor.handleOf(id) != null) _editor.reveal(id);
    });
  }

  // Moves the focus to the first control after the page's lines, or the last before them. The
  // lines are left out of the Tab order meanwhile, so none is stopped at or scrolled to.
  void _focusPastText({required bool backward}) {
    final inLines = [
      for (final node in _editor.blocksFocus.traversalDescendants)
        if (node.context?.findAncestorWidgetOfExactType<LineRow>() != null) node,
    ];
    final from = inLines.firstOrNull;
    if (from == null) return;
    for (final node in inLines) {
      node.skipTraversal = true;
    }
    // The move starts at a line and takes the focus on at once, before the line gets it.
    from.requestFocus();
    backward ? from.previousFocus() : from.nextFocus();
    for (final node in inLines) {
      node.skipTraversal = false;
    }
  }

  // A drag at `global` (null: it ended); each frame it stays near an edge the page scrolls,
  // faster nearer the edge.
  void _edgeScroll(Offset? global) {
    _pointer = global;
    if (global == null) {
      _edgeTimer?.cancel();
      _edgeTimer = null;
      return;
    }
    _edgeTimer ??= Timer.periodic(const Duration(milliseconds: 16), (_) => _stepNearEdge());
  }

  void _stepNearEdge() {
    final pointer = _pointer;
    final box = context.findRenderObject() as RenderBox?;
    if (pointer == null || box == null || !box.hasSize || !_scroll.hasClients) return;
    final y = box.globalToLocal(pointer).dy;
    final height = box.size.height;
    final double step;
    if (y < _edge) {
      step = -_fastest * (1 - y.clamp(0.0, _edge) / _edge);
    } else if (y > height - _edge) {
      step = _fastest * (1 - (height - y).clamp(0.0, _edge) / _edge);
    } else {
      return;
    }
    final position = _scroll.position;
    final to = (position.pixels + step).clamp(position.minScrollExtent, position.maxScrollExtent);
    if (to == position.pixels) return;
    position.jumpTo(to);
    // A selection drag reaches the lines scrolled under the still pointer.
    _editor.dragged(pointer);
  }

  Widget _row(int id) => _rows[id] ??= MeasuredRow(
    key: ValueKey((_editor.generation, id)),
    onHeight: (height) {
      final doc = _editor.document;
      final index = doc.indexOf(id);
      if (index >= 0) _heights.record(doc[index], height);
    },
    child: LineRow(editor: _editor, lineId: id),
  );

  // Tells where an item built from `old` stands now, null when its line is gone or hidden.
  int? Function(int item) _movedFrom(ShownLines old) {
    late final lines = MovedLines(old.doc, _editor.document);
    return (item) {
      if (item == 0) return 0;
      if (item > old.lines.length) return item - old.lines.length + _editor.shownCount;
      final line = old.lines[item - 1];
      final next = line < old.doc.length ? lines.startOf(line, line) : null;
      final shown = next == null ? -1 : _editor.shownPosition(next);
      return shown < 0 ? null : shown + 1;
    };
  }

  // The page's content height: items are the header, the lines that show, the space below
  // them and the footer.
  double _estimate(int lastIndex, double trailing) {
    final lines = _editor.shownCount;
    final finalItem = _footer == null ? lines + 1 : lines + 2;
    if (lastIndex >= finalItem) return _heights.end(trailing);
    final unbuilt = math.max(0, lines - lastIndex);
    return _heights.estimate(
      trailing: trailing,
      after: Iterable.generate(unbuilt, (n) => _editor.document[_editor.shownLine(lastIndex + n)]),
      fixed: (lastIndex <= lines ? _heights.underLines + _belowLines : 0) + _heights.footer,
    );
  }

  // Notifications from the page's own list, not a scrolling block inside it.
  bool _scrolled(ScrollNotification notification) {
    if (notification.depth != 0) return false;
    if (notification is ScrollStartNotification && notification.dragDetails != null) {
      _heights.hold();
    } else if (notification is ScrollEndNotification) {
      _heights.release();
    }
    return false;
  }

  // Whether `position` is under all the page holds, its footer too. A click there types below
  // the lines, as one right under them does.
  bool _underAll(Offset position) {
    final end = _end.currentContext?.findRenderObject() as RenderBox?;
    return end != null && end.attached && end.globalToLocal(position).dy >= end.size.height;
  }

  late final Widget _header = _Gutters(child: widget.header);

  late final Widget _below = Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      if (widget.underLines case final under?)
        MeasuredRow(
          onHeight: (height) => _heights.underLines = height,
          child: _Gutters(child: under),
        ),
      MouseRegion(
        cursor: _editor.editable ? SystemMouseCursors.text : MouseCursor.defer,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: _editor.typeBelow,
          child: SizedBox(key: widget.footer == null ? _end : null, height: _belowLines),
        ),
      ),
    ],
  );

  late final Widget? _footer = widget.footer == null
      ? null
      : MeasuredRow(
          key: _end,
          onHeight: (height) => _heights.footer = height,
          child: _Gutters(child: widget.footer!),
        );

  Future<void> _dropped(DropDoneDetails details) async {
    final files = [
      for (final item in details.files.whereType<DropItemFile>())
        (name: item.name, size: item.length, read: item.readAsBytes),
    ];
    await widget.files?.dropped(files, details.globalPosition);
  }

  // The margins either side of the page's text, their gutters included, in `width`. Beside the open comments the
  // page moves over by what they would cover, then narrows; where too little is left for its
  // lines, they lie over it as on a phone.
  (double left, double right) _sides(BuildContext context, double width, {required bool beside}) {
    final least = leftGutter(phone: false) + Space.xs;
    final note = NoteWidth.of(context);
    final side = ((width - note) / 2).clamp(least, double.infinity);
    const taken = threadsWidth + threadGutter;
    if (!beside || side >= taken || width - least - taken < threadsWidth) return (side, side);
    return ((width - note - taken).clamp(least, side), taken);
  }

  @override
  Widget build(BuildContext context) {
    final review = _editor.review;
    if (review == null) return _page(context, beside: false);
    final phone = isPhone(context);
    return ValueSelector<ThreadsView, bool>(
      listenable: review.view,
      select: (view) => !phone && view is! ThreadsClosed,
      builder: (context, beside, _) => _page(context, beside: beside),
    );
  }

  Widget _page(BuildContext context, {required bool beside}) {
    final phone = isPhone(context);
    if (beside != _beside.value) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _beside.value = beside;
      });
    }
    Widget list = ValueListenableBuilder<int>(
      valueListenable: _editor.layout,
      builder: (context, _, _) {
        if (_generation != _editor.generation) {
          _generation = _editor.generation;
          _rows.clear();
          _heights.clear();
        }
        final moved = _movedFrom(_built);
        _built = _editor.shownLines;
        final doc = _editor.document;
        _rows.removeWhere((id, _) => doc.indexOf(id) < 0);
        _heights.retain((id) => doc.indexOf(id) >= 0);
        return LayoutBuilder(
          builder: (context, constraints) {
            // A phone's page keeps only the handle's gutter and a finger's width of margin.
            final gutter = leftGutter(phone: phone);
            final (left, right) = phone
                ? (handleGutter + Space.xs, threadGutter)
                : _sides(context, constraints.maxWidth, beside: beside);
            return KeptPlaceList.custom(
              controller: _scroll,
              generation: _generation,
              beside: beside,
              moved: moved,
              // Each row's block handle (and fold caret) stands in the left margin, its
              // thread icons in the right. On a phone the thread gutter is wider than a
              // finger's margin, so it is the margin.
              padding: EdgeInsets.fromLTRB(
                left - gutter,
                phone ? _phoneTop : 0,
                right - threadGutter,
                phone ? keyboardBarHeight : 0,
              ),
              childrenDelegate: EstimatedRows(
                (context, index) {
                  // Lines folded away or in a closed toggle have no rows.
                  if (index == 0) return _header;
                  if (index > _editor.shownCount + 1) return _footer!;
                  if (index > _editor.shownCount) return _below;
                  return _row(_editor.idAt(_editor.shownLine(index - 1)));
                },
                childCount: _editor.shownCount + (_footer == null ? 2 : 3),
                findChildIndexCallback: (key) {
                  if (key is! ValueKey<(int, int)>) return null;
                  final (generation, id) = key.value;
                  if (generation != _editor.generation) return null;
                  final index = doc.indexOf(id);
                  final shown = index < 0 ? -1 : _editor.shownPosition(index);
                  return shown < 0 ? null : shown + 1;
                },
                estimate: _estimate,
              ),
            );
          },
        );
      },
    );
    list = NotificationListener<ScrollNotification>(
      onNotification: _scrolled,
      child: RawGestureDetector(
        behavior: HitTestBehavior.translucent,
        excludeFromSemantics: true,
        gestures: {
          _TapWhere: GestureRecognizerFactoryWithHandlers<_TapWhere>(
            () => _TapWhere(_underAll),
            (tap) => tap.onTap = _editor.typeBelow,
          ),
        },
        child: _editor.editable ? _TextCursorWhere(allows: _underAll, child: list) : list,
      ),
    );
    // Blocks selected with Esc hold the focus here, around the rows, for their keys. Tab goes
    // through the whole list, then to the comments over it.
    list = FocusArea(
      child: Focus(
        focusNode: _editor.blocksFocus,
        skipTraversal: true,
        onKeyEvent: (_, event) => blocksKey(_editor, event),
        child: list,
      ),
    );
    final files = widget.files;
    // Widget tests have no OS drop destination to attach to.
    if (files != null && !Platform.environment.containsKey('FLUTTER_TEST')) {
      list = DropTarget(onDragDone: _dropped, child: list);
    }
    final review = _editor.review;
    return EditorScope(
      editor: _editor,
      child: Stack(
        children: [
          Positioned.fill(child: list),
          Positioned.fill(
            child: EditorOverlay(editor: _editor, moves: _moves),
          ),
          if (review != null) Positioned.fill(child: ThreadsLayer(review: review)),
          if (phone) Positioned(left: 0, right: 0, bottom: 0, child: KeyboardBar(editor: _editor)),
          if (files != null)
            Positioned(
              left: 0,
              right: 0,
              bottom: Space.lg,
              child: Center(child: _ImportLine(files: files)),
            ),
        ],
      ),
    );
  }
}

// Taps only where `allows` says; elsewhere it stays out of the way, so drags on the page's
// blocks don't wait to be told from a tap.
class _TapWhere extends TapGestureRecognizer {
  _TapWhere(this.allows);

  final bool Function(Offset position) allows;

  @override
  bool isPointerAllowed(PointerDownEvent event) =>
      allows(event.position) && super.isPointerAllowed(event);
}

// The text cursor where `allows` says, as a click there types; elsewhere what it holds decides.
class _TextCursorWhere extends SingleChildRenderObjectWidget {
  const _TextCursorWhere({required this.allows, required super.child});

  final bool Function(Offset position) allows;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderTextCursorWhere(allows);

  @override
  void updateRenderObject(BuildContext context, _RenderTextCursorWhere renderObject) =>
      renderObject.allows = allows;
}

class _RenderTextCursorWhere extends RenderMouseRegion {
  _RenderTextCursorWhere(this.allows)
    : super(cursor: SystemMouseCursors.text, opaque: false, hitTestBehavior: .translucent);

  bool Function(Offset position) allows;

  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) =>
      allows(localToGlobal(position))
      ? super.hitTest(result, position: position)
      : child?.hitTest(result, position: position) ?? false;
}

// The header or footer in line with the rows' text, past their gutters.
class _Gutters extends StatelessWidget {
  const _Gutters({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.only(
      left: leftGutter(phone: isPhone(context)),
      right: threadGutter,
    ),
    child: child,
  );
}

// A file going in, or why it couldn't, in a small card at the page's foot.
class _ImportLine extends StatelessWidget {
  const _ImportLine({required this.files});

  final FileImport files;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<ImportStatus?>(
      valueListenable: files.status,
      builder: (context, status, _) => AnimatedSwitcher(
        duration: Motion.reduced(context) ? Duration.zero : Motion.overlay,
        child: switch (status) {
          null => const SizedBox.shrink(),
          ImportRunning(:final name) => _card(
            palette,
            key: const ValueKey('running'),
            children: [
              const AppProgress.spinner(size: 14),
              const SizedBox(width: Space.sm),
              Text(
                'Adding $name…',
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
            ],
          ),
          ImportFailed(:final words) => _card(
            palette,
            key: const ValueKey('failed'),
            children: [
              Icon(AppIcons.error, size: 16, color: palette.error),
              const SizedBox(width: Space.sm),
              Flexible(
                child: Text(
                  words,
                  style: TextStyle(fontSize: Font.ui, color: palette.error),
                ),
              ),
              const SizedBox(width: Space.sm),
              Pressable(
                label: 'Dismiss',
                onPressed: files.dismiss,
                padding: const EdgeInsets.all(Space.xxs),
                child: Icon(AppIcons.close, size: 16, color: palette.muted),
              ),
            ],
          ),
        },
      ),
    );
  }

  Widget _card(Palette palette, {required Key key, required List<Widget> children}) => Semantics(
    key: key,
    liveRegion: true,
    child: Container(
      constraints: const BoxConstraints(maxWidth: 520),
      padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.sm),
      decoration: BoxDecoration(
        color: palette.raised,
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Row(mainAxisSize: MainAxisSize.min, children: children),
    ),
  );
}
