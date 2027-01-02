part of 'table_block.dart';

// The room above and left of a table for its line bars, as wide as a heading's fold slot.
const tableLane = foldGutter;
// A bar's face, which leaves a gap to the table; the whole lane takes the press.
const _lineBarFace = 16.0;
const _dropLine = 2.0;

// Whether tables have line bars: with a mouse, on a page that can be edited.
bool hasTableLanes(BuildContext context, EditorController editor) =>
    editor.editable && !isTouch(context);

// The table's grid, drawn without the lanes before its first row and column.
class _LanedBorder extends TableBorder {
  const _LanedBorder(BorderSide side, this.lane)
    : super(
        top: side,
        right: side,
        bottom: side,
        left: side,
        horizontalInside: side,
        verticalInside: side,
      );

  final double lane;

  @override
  void paint(
    Canvas canvas,
    Rect rect, {
    required Iterable<double> rows,
    required Iterable<double> columns,
  }) {
    if (lane == 0) return super.paint(canvas, rect, rows: rows, columns: columns);
    super.paint(
      canvas,
      Rect.fromLTRB(rect.left + lane, rect.top + lane, rect.right, rect.bottom),
      rows: [for (final row in rows.skip(1)) row - lane],
      columns: [for (final column in columns.skip(1)) column - lane],
    );
  }
}

// What the bars show: the row and column whose bars are out, the line a bar is about (under
// the pointer, in its menu or dragged), the tint over that line and where a drag would drop it.
@immutable
class _LineMarks {
  const _LineMarks({this.row, this.column, this.active, this.tint, this.drop});

  final int? row;
  final int? column;
  final (TableSide, int)? active;
  final Rect? tint;
  final Rect? drop;

  bool shows(TableSide side, int index) =>
      active == (side, index) || (side == TableSide.row ? row : column) == index;
}

// The state behind a table's line bars. Only the bars and marks listen, so moving the pointer
// never rebuilds the table.
class _TableLines {
  _TableLines(this._table);

  final _TableBlockState _table;
  final marks = ValueNotifier(const _LineMarks());

  (int, int)? _cell;
  (TableSide, int)? _bar;
  // The line being dragged, the gap it is over and the pointer.
  ({TableSide side, int from, int to})? _drag;
  Offset? _dragAt;

  void dispose() => marks.dispose();

  RenderTable? get _box => _table._tableKey.currentContext?.findRenderObject() as RenderTable?;

  // The pointer went over a cell, or left the table (null).
  void over((int, int)? cell) {
    _cell = cell;
    if (cell == null) _bar = null;
    refresh();
  }

  void overBar(TableSide side, int index) {
    _bar = (side, index);
    _cell = null;
    refresh();
  }

  void leftBar(TableSide side, int index) {
    if (_bar != (side, index)) return;
    _bar = null;
    refresh();
  }

  void refresh() {
    final drag = _drag;
    final panel = _table._editor.panel.value;
    final menu = panel is TablePanel && panel.lineId == _table.widget.lineId ? panel : null;
    final active = drag != null
        ? (drag.side, drag.from)
        : switch (menu?.side) {
            TableSide.row => (TableSide.row, menu!.row),
            TableSide.column => (TableSide.column, menu!.column),
            null => menu == null ? _bar : null,
          };
    final cell = active != null
        ? null
        : menu != null
        ? (menu.row, menu.column)
        : _cell ?? _table._editing;
    marks.value = _LineMarks(
      row: cell?.$1,
      column: cell?.$2,
      active: active,
      tint: active == null ? null : _lineRect(active.$1, active.$2),
      drop: drag == null || drag.to == drag.from ? null : _dropRect(drag.side, drag.from, drag.to),
    );
  }

  void openMenu(Rect anchor, int row, int column, {TableSide? side}) {
    _table._focus.unfocus();
    _table._editor.openPanel(TablePanel(anchor, _table.widget.lineId, row, column, side: side));
  }

  // Where each row (or column) starts, and where the last one ends, in the table's box.
  List<double> _edges(TableSide side) {
    final box = _box;
    if (box == null || !box.hasSize) return const [];
    if (side == TableSide.row) {
      return [for (var row = 1; row < box.rows; row++) box.getRowBox(row).top, box.size.height];
    }
    var edge = tableLane;
    return [edge, for (final width in _table._laidWidths) edge += width];
  }

  Rect? _lineRect(TableSide side, int index) {
    final edges = _edges(side);
    if (index + 1 >= edges.length) return null;
    final size = _box!.size;
    return side == TableSide.row
        ? Rect.fromLTRB(tableLane, edges[index], size.width, edges[index + 1])
        : Rect.fromLTRB(edges[index], tableLane, edges[index + 1], size.height);
  }

  // The line in the gap the dragged row or column would move into.
  Rect? _dropRect(TableSide side, int from, int to) {
    final edges = _edges(side);
    final gap = to > from ? to + 1 : to;
    if (gap >= edges.length) return null;
    final size = _box!.size;
    final at = edges[gap] - _dropLine / 2;
    return side == TableSide.row
        ? Rect.fromLTWH(tableLane, at, size.width - tableLane, _dropLine)
        : Rect.fromLTWH(at, tableLane, _dropLine, size.height - tableLane);
  }

  bool canDrag(TableSide side, int index) => side == TableSide.column || index > 0;

  void dragStarted(TableSide side, int index, Offset global) {
    // The cell's text lets go first, as its cell may be another one after the move.
    _table._focus.unfocus();
    _drag = (side: side, from: index, to: index);
    dragged(global);
  }

  void dragged(Offset global) {
    _dragAt = global;
    _aim();
    if (_drag?.side == TableSide.row) _table._editor.edgeScroll?.call(global);
  }

  // Points the drag at the gap nearest the pointer, as the page is scrolled now.
  void _aim() {
    final drag = _drag;
    final at = _dragAt;
    final box = _box;
    if (drag == null || at == null || box == null) return;
    final local = box.globalToLocal(at);
    final along = drag.side == TableSide.row ? local.dy : local.dx;
    final edges = _edges(drag.side);
    var gap = 0;
    while (gap + 1 < edges.length && along > (edges[gap] + edges[gap + 1]) / 2) {
      gap++;
    }
    // Nothing goes above the header row.
    if (drag.side == TableSide.row) gap = math.max(1, gap);
    _drag = (side: drag.side, from: drag.from, to: gap > drag.from ? gap - 1 : gap);
    refresh();
  }

  void dropped() {
    _aim();
    final drag = _drag;
    cancelled();
    if (drag == null || drag.to == drag.from) return;
    final table = _table._current;
    final row = drag.side == TableSide.row;
    // The table may have changed under the drag.
    if (drag.from >= (row ? rowCount(table) : columnCount(table))) return;
    if (!(row ? canMoveRow(table, drag.from, drag.to) : canMoveColumn(table, drag.to))) return;
    _table._editor.replaceAtom(
      _table.widget.lineId,
      row ? moveRow(table, drag.from, drag.to) : moveColumn(table, drag.from, drag.to),
      typed: false,
    );
  }

  // A plain click ends here too, its drag never having started.
  void cancelled() {
    final drag = _drag;
    if (drag == null) return;
    if (drag.side == TableSide.row) _table._editor.edgeScroll?.call(null);
    _drag = null;
    _dragAt = null;
    refresh();
  }
}

// A row's or column's bar, as long as the line itself: a click opens its menu, a drag moves it.
class _LineBar extends StatelessWidget {
  const _LineBar({required this.lines, required this.side, required this.index});

  final _TableLines lines;
  final TableSide side;
  final int index;

  void _menu(Rect anchor) => side == TableSide.row
      ? lines.openMenu(anchor, index, 0, side: side)
      : lines.openMenu(anchor, 0, index, side: side);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final row = side == TableSide.row;
    final drags = lines.canDrag(side, index);
    void start(DragStartDetails details) => lines.dragStarted(side, index, details.globalPosition);
    void move(DragUpdateDetails details) => lines.dragged(details.globalPosition);
    void end(DragEndDetails _) => lines.dropped();
    return Semantics(
      container: true,
      button: true,
      label: '${row ? 'Row' : 'Column'} ${index + 1} menu',
      onTap: () {
        final box = context.findRenderObject()! as RenderBox;
        _menu(box.localToGlobal(Offset.zero) & box.size);
      },
      child: Tooltip(
        message: drags ? 'Drag to move, click for the menu' : 'Click for the menu',
        preferBelow: false,
        excludeFromSemantics: true,
        child: MouseRegion(
          cursor: drags ? SystemMouseCursors.grab : SystemMouseCursors.click,
          onEnter: (_) => lines.overBar(side, index),
          onExit: (_) => lines.leftBar(side, index),
          // Not a button for the keyboard, which has these in the cell's Ctrl+/ menu.
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            excludeFromSemantics: true,
            // At the pointer, as a long bar's own corner may be far from it.
            onTapUp: (details) => _menu(details.globalPosition & Size.zero),
            onSecondaryTapUp: (details) => _menu(details.globalPosition & Size.zero),
            onVerticalDragStart: row && drags ? start : null,
            onVerticalDragUpdate: row && drags ? move : null,
            onVerticalDragEnd: row && drags ? end : null,
            onVerticalDragCancel: row && drags ? lines.cancelled : null,
            onHorizontalDragStart: row ? null : start,
            onHorizontalDragUpdate: row ? null : move,
            onHorizontalDragEnd: row ? null : end,
            onHorizontalDragCancel: row ? null : lines.cancelled,
            child: SizedBox(
              width: row ? tableLane : null,
              height: row ? null : tableLane,
              child: Align(
                alignment: row ? Alignment.centerLeft : Alignment.topCenter,
                child: ValueSelector<_LineMarks, (bool, bool)>(
                  listenable: lines.marks,
                  select: (marks) => (marks.shows(side, index), marks.active == (side, index)),
                  builder: (context, state, grip) {
                    final (shown, active) = state;
                    return AnimatedOpacity(
                      opacity: shown ? 1 : 0,
                      duration: Motion.colourFor(context),
                      child: AnimatedContainer(
                        duration: Motion.colourFor(context),
                        width: row ? _lineBarFace : double.infinity,
                        height: row ? double.infinity : _lineBarFace,
                        // A hair between neighbours, so each reads as its own line's.
                        margin: row
                            ? const EdgeInsets.symmetric(vertical: 1)
                            : const EdgeInsets.symmetric(horizontal: 1),
                        decoration: BoxDecoration(
                          color: active ? palette.selected : palette.codeFill,
                          borderRadius: BorderRadius.circular(Space.radiusMark),
                        ),
                        child: grip,
                      ),
                    );
                  },
                  child: RotatedBox(
                    quarterTurns: row ? 0 : 1,
                    child: Icon(
                      drags ? AppIcons.dragHandle : AppIcons.more,
                      size: 14,
                      color: palette.muted,
                    ),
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

// A mark over the table: the tint on a bar's line, or the line where a drag would drop.
class _LineMark extends StatelessWidget {
  const _LineMark({required this.lines, required this.rect, required this.color});

  final _TableLines lines;
  final Rect? Function(_LineMarks marks) rect;
  final Color color;

  @override
  Widget build(BuildContext context) => ValueSelector<_LineMarks, Rect?>(
    listenable: lines.marks,
    select: rect,
    builder: (context, rect, _) => Positioned.fromRect(
      rect: rect ?? Rect.zero,
      child: IgnorePointer(child: ColoredBox(color: color)),
    ),
  );
}
