// How far an SVG transform can stretch and move what it holds, read as
// vector_graphics_compiler 1.3.8 reads it.
import 'dart:math' as math;

// The most a transform can stretch a line, and move the origin.
typedef SvgPlacing = ({double scale, double shift});

const _anywhere = (scale: double.infinity, shift: 0.0);

// A name is all that stands before its bracket.
final _function = RegExp(r'([^(]+)\(([^)]*)\)');
// A unit counts only where the number ends.
final _argument = RegExp(
  r'([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)(?:(?:rem|em|ex|px|pt|%)(?=[ ,-]|$))?',
);

// One scale inside another; only a scale of 0 gives 0.
double svgScales(double outer, double inner) {
  final both = outer * inner;
  return outer == 0 || inner == 0 ? both : math.max(both, 1e-100);
}

// What isn't read here could be any size.
SvgPlacing readSvgTransform(String transform) {
  var placing = (scale: 1.0, shift: 0.0);
  var at = 0;
  while (at < transform.length) {
    final function = _function.matchAsPrefix(transform, at);
    if (function == null) return _anywhere;
    at = function.end;
    final name = function[1]!.trim();
    final own = _place(name.startsWith(',') ? name.substring(1).trim() : name, function[2]!.trim());
    placing = (
      scale: svgScales(placing.scale, own.scale),
      shift: placing.shift + placing.scale * own.shift,
    );
  }
  return placing;
}

SvgPlacing _place(String name, String arguments) {
  if (arguments.replaceAll(_argument, '').replaceAll(',', '').trim().isNotEmpty) return _anywhere;
  final values = [for (final value in _argument.allMatches(arguments)) double.parse(value[1]!)];
  return switch ((name, values)) {
    ('translate', [final x, ...final rest]) => (
      scale: 1,
      shift: x.abs() + (rest.firstOrNull ?? 0).abs(),
    ),
    ('rotate', [_]) => (scale: 1, shift: 0),
    ('rotate', [_, final x, ...final rest]) => (
      scale: 1,
      shift: 2 * (x.abs() + (rest.firstOrNull ?? x).abs()),
    ),
    ('scale', [final x, ...final rest]) => (
      scale: math.max(x.abs(), (rest.firstOrNull ?? 0).abs()),
      shift: 0,
    ),
    ('skewX' || 'skewY', [final angle, ...]) => (scale: 1 + math.tan(angle).abs(), shift: 0),
    ('matrix', [final a, final b, final c, final d, final e, final f, ...]) => (
      scale: _stretch(a, b, c, d),
      shift: e.abs() + f.abs(),
    ),
    _ => _anywhere,
  };
}

double _stretch(double a, double b, double c, double d) {
  final largest = [a.abs(), b.abs(), c.abs(), d.abs()].reduce(math.max);
  if (largest == 0) return 0;
  // Divided first, as squaring a tiny number gives 0.
  final [p, q, r, s] = [a / largest, b / largest, c / largest, d / largest];
  final squares = p * p + q * q + r * r + s * s;
  final area = p * s - q * r;
  final spread = math.sqrt(math.max(0, squares * squares - 4 * area * area));
  return largest * math.sqrt((squares + spread) / 2);
}
