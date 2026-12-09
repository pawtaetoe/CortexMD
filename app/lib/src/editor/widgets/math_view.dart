// Math as RaTeX lays it out in Rust: glyph outlines and rules in ems, painted here at the
// text's size and colour, with the baseline where TeX puts it so inline math sits in the
// line. Layouts are kept per TeX and style; one that doesn't parse shows its source.
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import '../../rust/api/app.dart';
import '../../rust/api/math.dart';
import '../editor_backend.dart';

// Path commands in a MathPath's `ops`, as math.rs writes them.
const _move = 0;
const _line = 1;
const _quad = 2;
const _cubic = 3;
const _close = 4;

// A layout, or in words for the user why there is none, with RaTeX's own words as detail.
typedef MathResult = ({MathLayout? layout, String? error, String? detail});

const _formulaMistake = 'This formula has a mistake.';

// Insertion-ordered, so the first key is the least recently used.
final _layouts = <(String, bool), MathResult>{};
const _kept = 256;

// `tex` laid out as display (block) or text (inline) math, kept for next time.
MathResult layoutMath(EditorBackend backend, String tex, {required bool display}) {
  final key = (tex, display);
  final kept = _layouts.remove(key);
  if (kept != null) return _layouts[key] = kept;
  MathResult result;
  try {
    result = (layout: backend.mathLayout(tex, display: display), error: null, detail: null);
  } on BridgeError catch (error) {
    result = (layout: null, error: _formulaMistake, detail: error.message);
  }
  if (_layouts.length >= _kept) _layouts.remove(_layouts.keys.first);
  return _layouts[key] = result;
}

// An unfilled path's stroke in ems (RaTeX's SVG export uses 1.5 at 40 px).
const _strokeEm = 0.0375;

final _paths = Expando<List<(ui.Path, bool, int?)>>();

List<(ui.Path, bool, int?)> _pathsOf(MathLayout layout) => _paths[layout] ??= [
  for (final path in layout.paths) (_pathOf(path.ops), path.fill, path.color),
];

ui.Path _pathOf(Float32List ops) {
  final path = ui.Path();
  var at = 0;
  while (at < ops.length) {
    switch (ops[at].toInt()) {
      case _move:
        path.moveTo(ops[at + 1], ops[at + 2]);
        at += 3;
      case _line:
        path.lineTo(ops[at + 1], ops[at + 2]);
        at += 3;
      case _quad:
        path.quadraticBezierTo(ops[at + 1], ops[at + 2], ops[at + 3], ops[at + 4]);
        at += 5;
      case _cubic:
        path.cubicTo(ops[at + 1], ops[at + 2], ops[at + 3], ops[at + 4], ops[at + 5], ops[at + 6]);
        at += 7;
      case _close:
        path.close();
        at += 1;
      default:
        return path;
    }
  }
  return path;
}

// Laid-out math at `fontSize`, in `color` where the TeX sets none.
class MathPaint extends LeafRenderObjectWidget {
  const MathPaint({super.key, required this.layout, required this.fontSize, required this.color});

  final MathLayout layout;
  final double fontSize;
  final Color color;

  @override
  RenderObject createRenderObject(BuildContext context) => RenderMath(layout, fontSize, color);

  @override
  void updateRenderObject(BuildContext context, RenderMath renderObject) => renderObject
    ..math = layout
    ..fontSize = fontSize
    ..color = color;
}

class RenderMath extends RenderBox {
  RenderMath(this._layout, this._fontSize, this._color);

  MathLayout _layout;
  double _fontSize;
  Color _color;

  set math(MathLayout value) {
    if (identical(value, _layout)) return;
    _layout = value;
    markNeedsLayout();
  }

  set fontSize(double value) {
    if (value == _fontSize) return;
    _fontSize = value;
    markNeedsLayout();
  }

  set color(Color value) {
    if (value == _color) return;
    _color = value;
    markNeedsPaint();
  }

  Size get _natural =>
      Size(_layout.width * _fontSize, (_layout.height + _layout.depth) * _fontSize);

  @override
  double computeMinIntrinsicWidth(double height) => _natural.width;

  @override
  double computeMaxIntrinsicWidth(double height) => _natural.width;

  @override
  double computeMinIntrinsicHeight(double width) => _natural.height;

  @override
  double computeMaxIntrinsicHeight(double width) => _natural.height;

  @override
  Size computeDryLayout(BoxConstraints constraints) => constraints.constrain(_natural);

  @override
  void performLayout() => size = constraints.constrain(_natural);

  @override
  double computeDistanceToActualBaseline(TextBaseline baseline) => _layout.height * _fontSize;

  @override
  void paint(PaintingContext context, Offset offset) {
    final canvas = context.canvas
      ..save()
      ..translate(offset.dx, offset.dy)
      ..scale(_fontSize);
    final paint = Paint()
      ..isAntiAlias = true
      ..strokeWidth = _strokeEm;
    for (final (path, fill, color) in _pathsOf(_layout)) {
      paint
        ..color = color == null ? _color : Color(color)
        ..style = fill ? PaintingStyle.fill : PaintingStyle.stroke;
      canvas.drawPath(path, paint);
    }
    canvas.restore();
  }
}
