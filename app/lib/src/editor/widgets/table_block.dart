// An editable table: cells show their text with its marks and links; a click edits one
// in place. Tab and Shift+Tab move between cells (Tab past the last adds a row), Enter
// goes down a row, Esc stops editing. A cell's menu inserts and deletes rows and columns,
// and the bars along the bottom and right add one. A column's right border drags to set
// its width, kept as md-codec keeps widths. Each change is an undoable edit.
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../ui/motion.dart';
import '../../ui/tokens.dart';
import '../editor_controller.dart';
import '../inline_menu.dart';
import '../model/inline.dart';
import '../model/table_ops.dart';

// Markdown worth reading through md-codec: marks, links, math, escapes.
final _markdown = RegExp(r'[*_`~\[\]$\\<]');
// The narrowest a column gets, and how wide a border is to grab.
const _minColumn = 48.0;
const _edgeGrip = 9.0;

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
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _edit(at ~/ columns, at % columns);
    });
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
    Widget bar(String label, IconData icon, VoidCallback onTap, {required bool vertical}) =>
        Semantics(
          button: true,
          label: label,
          excludeSemantics: true,
          child: AnimatedOpacity(
            opacity: _hovered ? 1 : 0,
            duration: const Duration(milliseconds: 120),
            child: InkWell(
              onTap: onTap,
              borderRadius: BorderRadius.circular(Space.radiusSm),
              child: Container(
                width: vertical ? 18 : null,
                height: vertical ? null : 18,
                alignment: Alignment.center,
                decoration: BoxDecoration(
                  color: palette.codeFill,
                  borderRadius: BorderRadius.circular(Space.radiusSm),
                ),
                child: Icon(icon, size: 14, color: palette.muted),
              ),
            ),
          ),
        );
    final editable = _editor.editable;
    final table = LayoutBuilder(
      builder: (context, constraints) {
        final widths = _widths(constraints.maxWidth, columns);
        var edge = 0.0;
        return Stack(
          children: [
            Semantics(
              label: 'Table, $rows rows by $columns columns',
              container: true,
              child: Table(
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
                  padding: EdgeInsets.only(right: editable ? 18 + Space.xs : 0),
                  child: table,
                ),
                if (editable)
                  Positioned(
                    top: 0,
                    bottom: 0,
                    right: 0,
                    width: 18,
                    child: bar(
                      'Add a column',
                      Icons.add,
                      () => _editor.replaceAtom(
                        widget.lineId,
                        addColumn(widget.node, columns),
                        typed: false,
                      ),
                      vertical: true,
                    ),
                  ),
              ],
            ),
            if (editable) ...[
              const SizedBox(height: Space.xs),
              Padding(
                padding: const EdgeInsets.only(right: 18 + Space.xs),
                child: bar(
                  'Add a row',
                  Icons.add,
                  () => _editor.replaceAtom(widget.lineId, addRow(widget.node, rows), typed: false),
                  vertical: false,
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
    return Semantics(
      label: header ? 'Header cell' : 'Cell',
      button: !editing,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: editing || !_editor.editable ? null : () => _edit(row, column),
        child: Container(
          color: editing ? palette.accent.withAlpha(0x14) : (header ? palette.sidebar : null),
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
          constraints: const BoxConstraints(minHeight: 34),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Expanded(child: content),
              if (editing)
                Builder(
                  builder: (context) => Tooltip(
                    message: 'Rows and columns',
                    child: InkWell(
                      canRequestFocus: false,
                      onTap: () => _menu(context, row, column),
                      child: Icon(Icons.more_horiz, size: 16, color: palette.muted),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

// A column's right border, lit under the pointer and while dragged.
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
  var _dragging = false;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: 'Column width',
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
              duration: Motion.colour,
              width: 2,
              color: _lit || _dragging ? palette.accent : const Color(0x00000000),
            ),
          ),
        ),
      ),
    );
  }
}
