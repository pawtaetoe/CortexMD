// The page's height for its lazy list, so the scrollbar thumb moves smoothly. Flutter
// guesses the rows not yet laid out from the average of the rows on screen, which swings
// widely as a tall block (a code block, table or picture) comes and goes, and the thumb
// maps its position through that guess. Here every row laid out keeps its height, a text
// line not yet laid out counts by its rows of text at the measured height per row, and a
// drag holds the guess still.
import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../model/line.dart';

// Roughly how many characters fit on a row of text at the note's width.
const _charsPerRow = 80;

// Measured height and rows, of one kind of line or of all.
class _Pool {
  var height = 0.0;
  var rows = 0.0;

  void add(double height, double rows, [int sign = 1]) {
    this.height += sign * height;
    this.rows += sign * rows;
  }

  double? perRow() => rows > 0 ? height / rows : null;
}

class RowHeights {
  // Per line id, its height as laid out, kind and rows.
  final _measured = <int, ({double height, LineKind kind, double rows})>{};
  // Code rows are shorter than wrapped paragraph rows, and an atom is a picture, table
  // or embed, so each kind keeps its own height per row.
  final _kinds = {for (final kind in LineKind.values) kind: _Pool()};
  final _all = _Pool();
  // The footer's height, once built; it isn't a line, so it stays out of the averages.
  var footer = 0.0;
  // The height of what stands right under the lines, likewise.
  var underLines = 0.0;
  var _last = 0.0;
  double? _held;

  void record(Line line, double height) {
    _forget(line.id);
    final rows = _rowsOf(line);
    _measured[line.id] = (height: height, kind: line.kind, rows: rows);
    _kinds[line.kind]!.add(height, rows);
    _all.add(height, rows);
  }

  void _forget(int id) {
    final old = _measured.remove(id);
    if (old == null) return;
    _kinds[old.kind]!.add(old.height, old.rows, -1);
    _all.add(old.height, old.rows, -1);
  }

  // Forgets lines no longer in the page.
  void retain(bool Function(int id) keep) {
    for (final id in [..._measured.keys.where((id) => !keep(id))]) {
      _forget(id);
    }
  }

  void clear() {
    for (final id in [..._measured.keys]) {
      _forget(id);
    }
    footer = 0;
  }

  // While a drag holds, thumb position maps to page position in a straight line.
  void hold() => _held = _last;

  void release() => _held = null;

  // The content's full height, given the laid-out rows end at `trailing` and the lines
  // `after` them plus `fixed` pixels are still to come.
  double estimate({
    required double trailing,
    required Iterable<Line> after,
    required double fixed,
  }) {
    final held = _held;
    if (held != null) return _last = math.max(held, trailing);
    var total = trailing + fixed;
    for (final line in after) {
      total += _measured[line.id]?.height ?? _guess(line);
    }
    return _last = total;
  }

  // Every row is laid out, so the height is exact.
  double end(double trailing) => _last = trailing;

  double _guess(Line line) => _rowsOf(line) * (_kinds[line.kind]!.perRow() ?? _all.perRow() ?? 0);
}

// Lines don't change, so each one's rows are counted once.
final _rowsCache = Expando<double>();

// The rows of text a line takes, wrapping long ones; an atom counts as one.
double _rowsOf(Line line) {
  if (!line.isText) return 1;
  return _rowsCache[line] ??= () {
    var rows = 0;
    for (final part in line.text.split('\n')) {
      rows += 1 + part.length ~/ _charsPerRow;
    }
    return rows.toDouble();
  }();
}

// Reports its child's height each time it is laid out.
class MeasuredRow extends SingleChildRenderObjectWidget {
  const MeasuredRow({super.key, required this.onHeight, required super.child});

  final ValueChanged<double> onHeight;

  @override
  RenderObject createRenderObject(BuildContext context) => RenderMeasuredRow(onHeight);

  @override
  void updateRenderObject(BuildContext context, RenderMeasuredRow renderObject) {
    renderObject.onHeight = onHeight;
  }
}

class RenderMeasuredRow extends RenderProxyBox {
  RenderMeasuredRow(this.onHeight);

  ValueChanged<double> onHeight;

  @override
  void performLayout() {
    super.performLayout();
    onHeight(size.height);
  }
}

// The list's rows, with the page's height from `estimate` in place of Flutter's guess.
class EstimatedRows extends SliverChildBuilderDelegate {
  EstimatedRows(
    super.builder, {
    required int super.childCount,
    super.findChildIndexCallback,
    required this.estimate,
  });

  final double Function(int lastIndex, double trailing) estimate;

  @override
  double? estimateMaxScrollOffset(
    int firstIndex,
    int lastIndex,
    double leadingScrollOffset,
    double trailingScrollOffset,
  ) => estimate(lastIndex, trailingScrollOffset);
}
