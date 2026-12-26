// How long an SVG shape's outline is, for counting its dashes.
import 'dart:math' as math;

import 'package:path_parsing/path_parsing.dart';

// None of these is ever too low:
// - length: how many units of dash it takes up
// - reach: how far from the origin it goes
// - curves and longestCurve: how many curves it has, and the length of the longest
typedef SvgOutline = ({double length, double reach, int curves, double longestCurve});

const SvgOutline noOutline = (length: 0, reach: 0, curves: 0, longestCurve: 0);

SvgOutline svgPathOutline(String? data) {
  if (data == null || data.isEmpty) return noOutline;
  final path = _PathOutline();
  writeSvgPathDataToPath(data, path);
  return (
    length: path.length,
    reach: path.reach,
    curves: path.curves,
    longestCurve: path.longestCurve,
  );
}

// Adds up the lines through each curve's control points, never shorter than the curve.
class _PathOutline extends PathProxy {
  // flutter_svg moves along a curve by its parameter, so a slow start takes more dashes:
  // up to this many times the line to each control point.
  static const _slowness = [1.0, 9 / 8, 11 / 6];

  var length = 0.0;
  var reach = 0.0;
  var curves = 0;
  var longestCurve = 0.0;
  var _x = 0.0;
  var _y = 0.0;
  var _startX = 0.0;
  var _startY = 0.0;

  void _touch(double x, double y) => reach = math.max(reach, x.abs() + y.abs());

  // How far it moved.
  double _to(double x, double y) {
    _touch(x, y);
    final dx = x - _x;
    final dy = y - _y;
    _x = x;
    _y = y;
    final largest = math.max(dx.abs(), dy.abs());
    if (largest == 0) return 0;
    // Divided first, as squaring a tiny number gives 0.
    final across = dx / largest;
    final down = dy / largest;
    return largest * math.sqrt(across * across + down * down);
  }

  @override
  void moveTo(double x, double y) {
    _x = _startX = x;
    _y = _startY = y;
    _touch(x, y);
  }

  @override
  void lineTo(double x, double y) => length += _to(x, y);

  @override
  void cubicTo(double x1, double y1, double x2, double y2, double x3, double y3) {
    final first = _to(x1, y1);
    final second = _to(x2, y2);
    final third = _to(x3, y3);
    length += first * _slowness[0] + second * _slowness[1] + third * _slowness[2];
    curves++;
    longestCurve = math.max(longestCurve, first + second + third);
  }

  @override
  void close() => lineTo(_startX, _startY);
}
