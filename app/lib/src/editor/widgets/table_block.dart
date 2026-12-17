// An editable table: cells show their text with its marks and links; a click edits one
// in place. Tab and Shift+Tab move between cells (Tab past the last adds a row), Enter
// goes down a row, Esc stops editing, Ctrl+/ (⌘/) opens the block menu with the cell's Row
// and Column. A cell's menu inserts, duplicates, clears and deletes rows and columns; the
// bars along the bottom and right add one, or several when dragged. A column's right border drags to set
// its width, kept as md-codec keeps widths. Each change is an undoable edit.
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../ui/keys.dart';
import '../../ui/layout.dart';
import '../../ui/kit/motion.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import '../inline_menu.dart';
import '../model/inline.dart';
import '../model/table_ops.dart';

// Markdown worth reading through md-codec: marks, links, math, escapes.
final _markdown = RegExp(r'[*_`~\[\]$\\<]');
// The narrowest a column gets, and how wide a border is to grab.
const _minColumn = 48.0;
const _edgeGrip = 9.0;
// A cell's least height: one line of text and its padding.
const _cellMinHeight = 34.0;

class TableBlock extends StatefulWidget {
  const TableBlock({super.key, required this.editor, required this.lineId, required this.node});

  final EditorController editor;
  final int lineId;
  final Map<String, Object?> node;

  @override
  State<TableBlock> createState() => _TableBlockState();
}

class _TableBlockState extends State<TableBlock> {
  final _text = TextEditingController();
  final _focus = FocusNode(debugLabel: 'table cell');
  (int, int)? _editing;
  var _hovered = false;
  // A column being made wider or narrower, and its width so far.
  (int, double)? _resizing;
  final _tableKey = GlobalKey();
  // The last column's width as last laid out: a column bar's drag step.
  var _lastColumn = 0.0;

  EditorController get _editor => widget.editor;

  @override
  void initState() {
    super.initState();
    _focus.addListener(() {
      if (!_focus.hasFocus && _editing != null) setState(() => _editing = null);
    });
    if (_editor.takeEditOnMount(widget.lineId)) _edit(0, 0);
  }

  @override
  void dispose() {
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  // A cell's text to edit: plain, or inline Markdown when it has marks or atoms.
  String _cellText(int row, int column) {
    final inline = Inline.fromJson(cellContent(widget.node, row, column));
    if (inline.runs.every((run) => run.marks.isEmpty && run.atom == null)) return inline.text;
    final markdown = _editor.backend.markdownOf(
      jsonEncode({
        'type': 'doc',
        'content': [
          {'type': 'paragraph', 'content': inline.toJson()},
        ],
      }),
    );
    return markdown.trimRight();
  }

  List<Object?>? _contentOf(String text) {
    if (text.isEmpty) return null;
    if (!_markdown.hasMatch(text)) {
      return [
        {'type': 'text', 'text': text},
      ];
    }
    final doc = jsonDecode(_editor.backend.docOf(text)) as Map;
    final first = (doc['content'] as List?)?.firstOrNull;
    return first is Map && first['type'] == 'paragraph' ? first['content'] as List? : null;
  }

  void _edit(int row, int column) {
    setState(() => _editing = (row, column));
    _text
      ..text = _cellText(row, column)
      ..selection = TextSelection.collapsed(offset: _text.text.length);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  void _typed(String text) {
    final (row, column) = _editing!;
    _editor.replaceAtom(widget.lineId, setCell(widget.node, row, column, _contentOf(text)));
  }

  // Tab past the last cell adds a row.
  void _step(int step) {
    final (row, column) = _editing!;
    final columns = columnCount(widget.node);
    var at = row * columns + column + step;
    if (at < 0) return;
    if (at >= rowCount(widget.node) * columns) {
      _editor.replaceAtom(widget.lineId, addRow(widget.node, rowCount(widget.node)), typed: false);
      at = rowCount(_editor.document.byId(widget.lineId)!.node!) * columns - columns;
    }
    // A key press builds nothing itself, so a frame is asked for to carry the move.
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (mounted) _edit(at ~/ columns, at % columns);
      })
      ..ensureVisualUpdate();
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent || _editing == null) return KeyEventResult.ignored;
    final shift = HardwareKeyboard.instance.isShiftPressed;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.tab:
        _step(shift ? -1 : 1);
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter when !shift:
        _step(columnCount(widget.node));
      case LogicalKeyboardKey.escape:
        _focus.unfocus();
      // The block menu, with this cell's Row and Column.
      case LogicalKeyboardKey.slash when commandHeld:
        final (row, column) = _editing!;
        final cell = _focus.context?.findRenderObject() as RenderBox?;
        final anchor = cell == null ? Rect.zero : cell.localToGlobal(Offset.zero) & cell.size;
        // The cell lets go of the keyboard, so the menu takes it.
        _focus.unfocus();
        _editor.openPanel(BlockMenuPanel(anchor, widget.lineId, cell: (row, column)));
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  void _menu(BuildContext context, int row, int column) {
    final box = context.findRenderObject()! as RenderBox;
    _editor.openPanel(
      TablePanel(box.localToGlobal(Offset.zero) & box.size, widget.lineId, row, column),
    );
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final rows = rowCount(widget.node);
    final columns = columnCount(widget.node);
    final style = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text);
    final editable = _editor.editable;
    final table = LayoutBuilder(
      builder: (context, constraints) {
        final widths = _widths(constraints.maxWidth, columns);
        _lastColumn = widths.isEmpty ? 0 : widths.last;
        var edge = 0.0;
        return Stack(
          children: [
            Semantics(
              label: 'Table, $rows rows by $columns columns',
              container: true,
              child: Table(
                key: _tableKey,
                border: TableBorder.all(color: palette.border, width: 0.5),
                columnWidths: {
                  for (var column = 0; column < columns; column++)
                    column: FixedColumnWidth(widths[column]),
                },
                children: [
                  for (var row = 0; row < rows; row++)
                    TableRow(
                      children: [
                        for (var column = 0; column < columns; column++)
                          _cell(context, row, column, style, palette),
                      ],
                    ),
                ],
              ),
            ),
            // A border dragged sets the width of the column on its left.
            if (editable)
              for (var column = 0; column < columns; column++)
                Positioned(
                  left: (edge += widths[column]) - _edgeGrip / 2,
                  top: 0,
                  bottom: 0,
                  width: _edgeGrip,
                  child: _ColumnEdge(
                    onStart: () => _resizing = (column, widths[column]),
                    onDrag: (delta) => setState(() {
                      final (at, width) = _resizing!;
                      _resizing = (at, (width + delta).clamp(_minColumn, constraints.maxWidth));
                    }),
                    onEnd: _resized,
                  ),
                ),
          ],
        );
      },
    );
    final lane = _barLane(context);
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Focus(
        onKeyEvent: _key,
        skipTraversal: true,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Stack(
              children: [
                Padding(
                  padding: EdgeInsets.only(right: editable ? lane + Space.xs : 0),
                  child: table,
                ),
                if (editable)
                  Positioned(
                    top: 0,
                    bottom: 0,
                    right: 0,
                    width: lane,
                    child: AddLinesBar(
                      label: 'Add a column. Drag to add several.',
                      vertical: true,
                      shown: _hovered,
                      step: () => _lastColumn,
                      onAdd: (count) => _append(rows: false, count),
                      onTakeBack: (count) => _takeBack(rows: false, count),
                    ),
                  ),
              ],
            ),
            if (editable) ...[
              const SizedBox(height: Space.xs),
              Padding(
                padding: EdgeInsets.only(right: lane + Space.xs),
                child: AddLinesBar(
                  label: 'Add a row. Drag to add several.',
                  vertical: false,
                  shown: _hovered,
                  step: () {
                    final box = _tableKey.currentContext?.findRenderObject() as RenderBox?;
                    final count = rowCount(_current);
                    return box == null || count == 0 ? 0 : box.size.height / count;
                  },
                  onAdd: (count) => _append(rows: true, count),
                  onTakeBack: (count) => _takeBack(rows: true, count),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  // Each column's width in `room`: its own (the one being dragged as it goes), the rest
  // sharing what is left; set widths shrink together when they would leave too little.
  List<double> _widths(double room, int columns) {
    final set = columnWidths(widget.node);
    final resizing = _resizing;
    final fixed = [
      for (var column = 0; column < columns; column++)
        resizing?.$1 == column ? resizing!.$2 : set[column],
    ];
    final free = fixed.where((width) => width == null).length;
    final taken = fixed.fold(0.0, (sum, width) => sum + (width ?? 0));
    final left = room - free * _minColumn;
    final scale = taken > left && taken > 0 ? (left / taken).clamp(0.0, 1.0) : 1.0;
    final share = free == 0 ? 0.0 : (room - taken * scale) / free;
    return [
      for (final width in fixed)
        width == null ? share.clamp(_minColumn, room) : (width * scale).clamp(_minColumn, room),
    ];
  }

  // The table as it is now, which a drag of a + bar changes before this rebuilds.
  Map<String, Object?> get _current => _editor.document.byId(widget.lineId)?.node ?? widget.node;

  // `count` empty rows (or columns) at the end, as one edit.
  void _append(int count, {required bool rows}) {
    var table = _current;
    for (var added = 0; added < count; added++) {
      table = rows ? addRow(table, rowCount(table)) : addColumn(table, columnCount(table));
    }
    _editor.replaceAtom(widget.lineId, table, typed: false);
  }

  // Takes back up to `count` rows (or columns) from the end while they are still empty;
  // how many it took.
  int _takeBack(int count, {required bool rows}) {
    var table = _current;
    var taken = 0;
    while (taken < count) {
      final last = (rows ? rowCount(table) : columnCount(table)) - 1;
      final empty = rows
          ? canDeleteRow(table, last) && isRowEmpty(table, last)
          : canDeleteColumn(table) && isColumnEmpty(table, last);
      if (!empty) break;
      table = rows ? removeRow(table, last) : removeColumn(table, last);
      taken++;
    }
    if (taken > 0) _editor.replaceAtom(widget.lineId, table, typed: false);
    return taken;
  }

  void _resized() {
    final resizing = _resizing;
    if (resizing == null) return;
    final (column, width) = resizing;
    _editor.replaceAtom(widget.lineId, setColumnWidth(widget.node, column, width), typed: false);
    setState(() => _resizing = null);
  }

  Widget _cell(BuildContext context, int row, int column, TextStyle style, Palette palette) {
    final header = isHeader(widget.node, row, column);
    final shown = header ? style.copyWith(fontWeight: FontWeight.w600) : style;
    final editing = _editing == (row, column);
    final Widget content;
    if (editing) {
      content = TextField(
        controller: _text,
        focusNode: _focus,
        maxLines: null,
        style: shown,
        cursorColor: palette.text,
        decoration: const InputDecoration.collapsed(hintText: null),
        onChanged: _typed,
      );
    } else {
      final inline = Inline.fromJson(cellContent(widget.node, row, column));
      content = Text.rich(
        TextSpan(
          style: shown,
          children: [
            for (final run in inline.runs)
              run.atom != null && run.text == atomChar
                  ? _editor.look.atom(context, run, shown)
                  : TextSpan(
                      text: run.text,
                      style: run.marks.isEmpty ? null : _editor.look.markStyle(context, run.marks),
                    ),
          ],
        ),
      );
    }
    final body = Container(
      padding: const EdgeInsets.symmetric(horizontal: Space.snug, vertical: Space.tight),
      constraints: const BoxConstraints(minHeight: _cellMinHeight),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(child: content),
          if (editing)
            Builder(
              builder: (context) => Tooltip(
                message: 'Rows and columns',
                // The cell's text keeps the focus, so the button never takes it.
                child: ExcludeFocus(
                  child: Pressable(
                    onPressed: () => _menu(context, row, column),
                    label: 'Rows and columns',
                    padding: const EdgeInsets.all(Space.xxs),
                    child: Icon(Icons.more_horiz, size: 16, color: palette.muted),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
    return Semantics(
      label: header ? 'Header cell' : 'Cell',
      child: Container(
        color: editing ? palette.accent.withAlpha(0x14) : (header ? palette.sidebar : null),
        // While editing, the text field owns Enter and Space, so no button wraps it.
        child: editing || !_editor.editable
            ? body
            : Pressable(
                onPressed: () => _edit(row, column),
                padding: EdgeInsets.zero,
                radius: 0,
                growHit: false,
                hoverFill: Palette.clear,
                child: body,
              ),
      ),
    );
  }
}

// A + bar along the table's bottom (rows) or right side (columns): a tap adds one; a drag
// adds one per row or column passed, and dragging back takes away only the ones this drag
// added, while they are still empty. Public so tests can find it.
class AddLinesBar extends StatefulWidget {
  const AddLinesBar({
    super.key,
    required this.label,
    required this.vertical,
    required this.shown,
    required this.step,
    required this.onAdd,
    required this.onTakeBack,
  });

  final String label;
  // A column bar stands upright and is dragged sideways.
  final bool vertical;
  // Whether the pointer is over the table.
  final bool shown;
  // How far a drag goes for each line: the last row's height or column's width.
  final double Function() step;
  final void Function(int count) onAdd;
  // Takes back up to `count` lines, saying how many it took.
  final int Function(int count) onTakeBack;

  @override
  State<AddLinesBar> createState() => _AddLinesBarState();
}

// The least a drag goes for each line.
const _leastStep = 24.0;
// A + bar's slim face, and the room along the table it takes with the hit area around it.
const _barThickness = 18.0;

double _barLane(BuildContext context) => math.max(_barThickness, minHit(context));

class _AddLinesBarState extends State<AddLinesBar> {
  var _dragging = false;
  var _focused = false;
  var _travel = 0.0;
  var _step = _leastStep;
  var _added = 0;

  void _start(DragStartDetails _) => setState(() {
    _dragging = true;
    _travel = 0;
    _added = 0;
    _step = widget.step().clamp(_leastStep, double.infinity);
  });

  void _move(DragUpdateDetails details) {
    _travel += details.primaryDelta ?? 0;
    final wanted = (_travel / _step).round().clamp(0, 1 << 20);
    if (wanted > _added) {
      widget.onAdd(wanted - _added);
      _added = wanted;
    } else if (wanted < _added) {
      _added -= widget.onTakeBack(_added - wanted);
    }
  }

  void _end([Object? _]) => setState(() => _dragging = false);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final vertical = widget.vertical;
    // A touch screen has no pointer to show it by; the keyboard shows it by focus.
    final shown = widget.shown || _dragging || _focused || isTouch(context);
    final duration = Motion.colourFor(context);
    // The drag stays on this detector; the tap, the focus and the name are the button's.
    return IgnorePointer(
      ignoring: !shown,
      child: AnimatedOpacity(
        opacity: shown ? 1 : 0,
        duration: duration,
        alwaysIncludeSemantics: true,
        child: Focus(
          canRequestFocus: false,
          skipTraversal: true,
          onFocusChange: (focused) => setState(() => _focused = focused),
          child: GestureDetector(
            onVerticalDragStart: vertical ? null : _start,
            onVerticalDragUpdate: vertical ? null : _move,
            onVerticalDragEnd: vertical ? null : _end,
            onVerticalDragCancel: vertical ? null : _end,
            onHorizontalDragStart: vertical ? _start : null,
            onHorizontalDragUpdate: vertical ? _move : null,
            onHorizontalDragEnd: vertical ? _end : null,
            onHorizontalDragCancel: vertical ? _end : null,
            child: Pressable(
              onPressed: () => widget.onAdd(1),
              label: widget.label,
              padding: EdgeInsets.zero,
              // The bar's face stays slim; the button around it is a finger wide on touch.
              child: Center(
                child: SizedBox(
                  width: vertical ? _barThickness : double.infinity,
                  height: vertical ? double.infinity : _barThickness,
                  child: AnimatedContainer(
                    duration: duration,
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      color: _dragging ? palette.selected : palette.codeFill,
                      borderRadius: BorderRadius.circular(Space.radiusSm),
                    ),
                    child: Icon(Icons.add, size: 14, color: palette.muted),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

// How far an arrow key moves a column's border.
const _nudgeStep = 16.0;

// A column's right border, lit under the pointer, in focus and while dragged. Arrow keys move
// it, as a drag does.
class _ColumnEdge extends StatefulWidget {
  const _ColumnEdge({required this.onStart, required this.onDrag, required this.onEnd});

  final VoidCallback onStart;
  final ValueChanged<double> onDrag;
  final VoidCallback onEnd;

  @override
  State<_ColumnEdge> createState() => _ColumnEdgeState();
}

class _ColumnEdgeState extends State<_ColumnEdge> {
  var _lit = false;
  var _focused = false;
  var _dragging = false;

  // A keyboard or screen-reader nudge is a whole drag of `delta`.
  void _nudge(double delta) {
    widget.onStart();
    widget.onDrag(delta);
    widget.onEnd();
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowLeft:
        _nudge(-_nudgeStep);
      case LogicalKeyboardKey.arrowRight:
        _nudge(_nudgeStep);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: 'Column width',
      hint: 'Left and right arrows change it',
      focusable: true,
      onIncrease: () => _nudge(_nudgeStep),
      onDecrease: () => _nudge(-_nudgeStep),
      child: Focus(
        onFocusChange: (focused) => setState(() => _focused = focused),
        onKeyEvent: _key,
        child: MouseRegion(
          cursor: SystemMouseCursors.resizeColumn,
          onEnter: (_) => setState(() => _lit = true),
          onExit: (_) => setState(() => _lit = false),
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onHorizontalDragStart: (_) {
              setState(() => _dragging = true);
              widget.onStart();
            },
            onHorizontalDragUpdate: (details) => widget.onDrag(details.primaryDelta ?? 0),
            onHorizontalDragEnd: (_) {
              setState(() => _dragging = false);
              widget.onEnd();
            },
            child: Center(
              child: AnimatedContainer(
                duration: Motion.colourFor(context),
                width: 2,
                color: _lit || _focused || _dragging ? palette.accent : Palette.clear,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
