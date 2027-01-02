// An editable table: cells show their text with its marks and links; a click edits one
// in place. Tab and Shift+Tab move between cells (Tab past the last adds a row), Enter
// goes down a row, Esc selects the table, Ctrl+/ (⌘/) opens the block menu with the cell's Row
// and Column. With a mouse, a bar as wide as the column above it and one as tall as the row
// beside it open that line's menu and drag to move it, and a right-click on a cell opens both
// groups; on touch the cell being edited has a button for them. The bars along the bottom and
// right add one, or several when dragged. A column's right border drags to set its width, kept
// as md-codec keeps widths. Each change is an undoable edit.
// The + bars and a column's border grip are in table_bars.dart, the rows' and columns' own
// bars in table_line_bars.dart.
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderTable;
import 'package:flutter/services.dart';

import '../../ui/keys.dart';
import '../../ui/kit/app_icons.dart';
import '../../ui/layout.dart';
import '../../ui/kit/motion.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/selector.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import '../inline_menu.dart';
import '../model/inline.dart';
import '../model/table_ops.dart';
import 'block_handle.dart';
import 'inline_edges.dart';
import 'line_hint.dart';
import 'web_links.dart';
import 'web_pictures.dart';

part 'table_bars.dart';
part 'table_line_bars.dart';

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
  // The columns' widths as last laid out.
  var _laidWidths = const <double>[];
  // The table as typing in a cell last made it.
  Map<String, Object?>? _typedNode;
  late final _lines = _TableLines(this);

  EditorController get _editor => widget.editor;

  @override
  void initState() {
    super.initState();
    _focus.addListener(() {
      if (_focus.hasFocus || _editing == null) return;
      setState(() => _editing = null);
      _lines.refresh();
    });
    _editor.panel.addListener(_lines.refresh);
    if (_editor.takeEditOnMount(widget.lineId)) _edit(0, 0);
  }

  @override
  void didUpdateWidget(TableBlock old) {
    super.didUpdateWidget(old);
    if (identical(widget.node, old.node)) return;
    final typed = identical(widget.node, _typedNode);
    // Once laid out, as the marks stand where the lines now are.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (!typed) _reread();
      _lines.refresh();
    });
  }

  // A change from elsewhere (a menu, an undo) may have put another cell where one is being
  // edited, so its text is read again, or typing would write the old text over it.
  void _reread() {
    final editing = _editing;
    if (editing == null) return;
    final (row, column) = editing;
    if (row >= rowCount(widget.node) || column >= columnCount(widget.node)) {
      _focus.unfocus();
      return;
    }
    final text = _cellText(row, column);
    if (text == _text.text) return;
    _text.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
  }

  @override
  void dispose() {
    _editor.panel.removeListener(_lines.refresh);
    _lines.dispose();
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
    _lines.refresh();
    _text
      ..text = _cellText(row, column)
      ..selection = TextSelection.collapsed(offset: _text.text.length);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  void _typed(String text) {
    final (row, column) = _editing!;
    final typed = setCell(widget.node, row, column, _contentOf(text));
    _typedNode = typed;
    _editor.replaceAtom(widget.lineId, typed);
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
      // The table is selected whole, as a line's block is, so Tab can leave it.
      case LogicalKeyboardKey.escape:
        _editor.selectBlock(widget.lineId);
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
    final lanes = hasTableLanes(context, _editor);
    final inset = lanes ? tableLane : 0.0;
    final table = LayoutBuilder(
      builder: (context, constraints) {
        final room = constraints.maxWidth - inset;
        final widths = _laidWidths = _widths(room, columns);
        // The bars are cells before the first row and column, so each is laid out with its line.
        final first = lanes ? 1 : 0;
        var edge = inset;
        return Stack(
          children: [
            Semantics(
              label: 'Table, $rows rows by $columns columns',
              container: true,
              child: Table(
                key: _tableKey,
                border: _LanedBorder(BorderSide(color: palette.border, width: 0.5), inset),
                columnWidths: {
                  if (lanes) 0: const FixedColumnWidth(tableLane),
                  for (var column = 0; column < columns; column++)
                    column + first: FixedColumnWidth(widths[column]),
                },
                children: [
                  if (lanes)
                    TableRow(
                      children: [
                        const SizedBox(height: tableLane),
                        for (var column = 0; column < columns; column++)
                          _LineBar(lines: _lines, side: TableSide.column, index: column),
                      ],
                    ),
                  for (var row = 0; row < rows; row++)
                    TableRow(
                      children: [
                        if (lanes)
                          TableCell(
                            verticalAlignment: TableCellVerticalAlignment.fill,
                            child: _LineBar(lines: _lines, side: TableSide.row, index: row),
                          ),
                        for (var column = 0; column < columns; column++)
                          _cell(context, row, column, columns, style, palette),
                      ],
                    ),
                ],
              ),
            ),
            if (lanes) ...[
              _LineMark(
                lines: _lines,
                rect: (marks) => marks.tint,
                color: palette.accent.withAlpha(0x14),
              ),
              _LineMark(lines: _lines, rect: (marks) => marks.drop, color: palette.accent),
            ],
            // A border dragged sets the width of the column on its left.
            if (editable)
              for (var column = 0; column < columns; column++)
                Positioned(
                  left: (edge += widths[column]) - _edgeGrip / 2,
                  top: inset,
                  bottom: 0,
                  width: _edgeGrip,
                  child: _ColumnEdge(
                    onStart: () => _resizing = (column, widths[column]),
                    onDrag: (delta) => setState(() {
                      final (at, width) = _resizing!;
                      _resizing = (at, (width + delta).clamp(_minColumn, room));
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
      onExit: (_) {
        setState(() => _hovered = false);
        _lines.over(null);
      },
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
                    top: inset,
                    bottom: 0,
                    right: 0,
                    width: lane,
                    child: AddLinesBar(
                      label: 'Add a column. Drag to add several.',
                      vertical: true,
                      shown: _hovered,
                      step: () => _laidWidths.lastOrNull ?? 0,
                      onAdd: (count) => _append(rows: false, count),
                      onTakeBack: (count) => _takeBack(rows: false, count),
                    ),
                  ),
              ],
            ),
            if (editable) ...[
              const SizedBox(height: Space.xs),
              Padding(
                padding: EdgeInsets.only(left: inset, right: lane + Space.xs),
                child: AddLinesBar(
                  label: 'Add a row. Drag to add several.',
                  vertical: false,
                  shown: _hovered,
                  step: () {
                    final box = _tableKey.currentContext?.findRenderObject() as RenderBox?;
                    final count = rowCount(_current);
                    return box == null || count == 0 ? 0 : (box.size.height - inset) / count;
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

  Widget _cell(
    BuildContext context,
    int row,
    int column,
    int columns,
    TextStyle style,
    Palette palette,
  ) {
    final header = isHeader(widget.node, row, column);
    final shown = header ? style.copyWith(fontWeight: FontWeight.w600) : style;
    final editing = _editing == (row, column);
    final lanes = hasTableLanes(context, _editor);
    final Widget content;
    if (editing) {
      content = LeaveTextHint(
        focus: _focus,
        child: TextField(
          controller: _text,
          focusNode: _focus,
          maxLines: null,
          style: shown,
          cursorColor: palette.text,
          decoration: const InputDecoration.collapsed(hintText: null),
          onChanged: _typed,
          contextMenuBuilder: lanes
              ? (context, field) => _textMenu(field, row, column)
              : const TextField().contextMenuBuilder,
        ),
      );
    } else {
      final inline = Inline.fromJson(cellContent(widget.node, row, column));
      content = InlineEdges(
        runs: () => inline.runs,
        review: _editor.review,
        child: WebLinkText(
          inline: inline,
          onOpen: _editor.onOpenWebLink,
          child: Text.rich(
            TextSpan(
              style: shown,
              children: [
                for (final run in inline.runs)
                  run.atom != null && run.text == atomChar
                      ? _editor.look.atom(context, run, shown)
                      : TextSpan(
                          text: run.text,
                          style: run.marks.isEmpty
                              ? null
                              : _editor.look.markStyle(context, run.marks),
                        ),
              ],
            ),
          ),
        ),
      );
    }
    final images = _editor.webImages;
    final body = Container(
      padding: const EdgeInsets.symmetric(horizontal: Space.snug, vertical: Space.tight),
      constraints: const BoxConstraints(minHeight: _cellMinHeight),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(
            child: images == null
                ? content
                : Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      content,
                      WebPictures(
                        images: images,
                        spot: (line: widget.lineId, cell: row * columns + column),
                      ),
                    ],
                  ),
          ),
          if (editing && !lanes)
            Builder(
              builder: (context) => Tooltip(
                message: 'Rows and columns',
                // The cell's text keeps the focus, so the button never takes it.
                child: ExcludeFocus(
                  child: Pressable(
                    onPressed: () => _menu(context, row, column),
                    label: 'Rows and columns',
                    padding: const EdgeInsets.all(Space.xxs),
                    child: Icon(AppIcons.more, size: 16, color: palette.muted),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
    final cell = Semantics(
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
                cursor: SystemMouseCursors.text,
                child: body,
              ),
      ),
    );
    if (!lanes) return cell;
    return MouseRegion(
      onEnter: (_) => _lines.over((row, column)),
      // While its text is edited, the text's own menu opens, with an entry for this one.
      child: GestureDetector(
        onSecondaryTapUp: editing
            ? null
            : (details) => _lines.openMenu(details.globalPosition & Size.zero, row, column),
        child: cell,
      ),
    );
  }

  // The usual cut, copy and paste, then the cell's rows and columns.
  Widget _textMenu(EditableTextState field, int row, int column) {
    final anchors = field.contextMenuAnchors;
    return AdaptiveTextSelectionToolbar.buttonItems(
      anchors: anchors,
      buttonItems: [
        ...field.contextMenuButtonItems,
        ContextMenuButtonItem(
          label: 'Rows and columns',
          onPressed: () {
            ContextMenuController.removeAny();
            _lines.openMenu(anchors.primaryAnchor & Size.zero, row, column);
          },
        ),
      ],
    );
  }
}
