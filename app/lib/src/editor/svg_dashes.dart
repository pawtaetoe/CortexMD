// Whether a stored SVG asks for more dashes than can be drawn. flutter_svg cuts every
// dashed line into its pieces, so a few bytes can take gigabytes. Only that is checked
// here, read with the same XML and path readers, and every length is an upper bound.
// Follows vector_graphics_compiler 1.3.8.
import 'dart:math' as math;

import 'package:path_parsing/path_parsing.dart';
import 'package:xml/xml_events.dart';

const _maxDashes = 100000;
// Elements looked at, counting what each `<use>` brings in again.
const _maxVisits = 200000;
// How many mean dashes from the origin a line may lie, so adding a dash still moves along it.
const _maxReach = 1e9;

const _units = ['rem', 'em', 'ex', 'px', 'pt', '%'];

// A number in a transform. A unit counts only where the number ends.
final _argument = RegExp(
  r'([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)(?:(?:rem|em|ex|px|pt|%)(?=[ ,-]|$))?',
);
final _function = RegExp(r'([a-zA-Z]+)\s*\(([^)]*)\)');
final _separator = RegExp(r'[ ,]+');

// One round of dashes and gaps: its length, and how many it has.
typedef _Round = ({double length, int count});

// The most a transform can stretch a line, and move the origin.
typedef _Placing = ({double scale, double shift});

// A shape's length, and how far from the origin it goes. Both may be too high.
typedef _Outline = ({double length, double reach});

class _Element {
  _Element(this.name, this.attributes);

  final String name;
  final Map<String, String> attributes;
  final children = <_Element>[];
}

// The name may also be written with character codes.
bool hasTooManyDashes(String svg) =>
    (svg.contains('stroke-dasharray') || svg.contains('&')) && _Dashes(svg).tooMany;

class _Dashes {
  _Dashes(String svg) {
    final open = [_root];
    for (final event in parseEvents(svg)) {
      if (event is XmlStartElementEvent) {
        final element = _Element(event.localName, _attributes(event));
        open.last.children.add(element);
        if (!event.isSelfClosing) open.add(element);
        _register(element);
      } else if (event is XmlEndElementEvent && open.length > 1) {
        open.removeLast();
      }
    }
  }

  final _root = _Element('', const {});
  final _byId = <String, List<_Element>>{};
  final _used = <String>{};
  // What percentages are of, at most.
  var _viewport = 0.0;
  var _dashed = false;
  var _elements = 0;
  var _filterLayers = 0;
  // The furthest a filter can move what it draws.
  var _filterShift = 0.0;
  var _visits = 0;
  var _count = 0.0;

  bool get tooMany {
    if (!_dashed) return false;
    _walk(_root, placing: (scale: 1, shift: 0), round: null, times: 1);
    return _visits > _maxVisits || !(_count <= _maxDashes);
  }

  Map<String, String> _attributes(XmlStartElementEvent event) {
    final attributes = <String, String>{};
    for (final attribute in event.attributes) {
      final value = attribute.value.trim();
      if (attribute.localName != 'style') {
        if (value != 'inherit') attributes[attribute.localName] = value;
        continue;
      }
      for (final property in value.split(';')) {
        final parts = property.split(':');
        if (parts.length > 1 && parts[1].trim() != 'inherit') {
          attributes[parts[0].trim()] = parts[1].trim();
        }
      }
    }
    return attributes;
  }

  void _register(_Element element) {
    _elements++;
    if (element.attributes.containsKey('stroke-dasharray')) _dashed = true;
    if (element.name == 'feMergeNode') _filterLayers++;
    if (element.name == 'feOffset') {
      _filterShift +=
          _plain(element.attributes['dx']).abs() + _plain(element.attributes['dy']).abs();
    }
    if (element.attributes['id'] case final id?) (_byId['#$id'] ??= []).add(element);
    final box = element.attributes['viewBox']?.split(_separator) ?? const [];
    for (final size in [
      ...box.skip(2),
      element.attributes['width'],
      element.attributes['height'],
    ]) {
      final length = _length(size);
      if (length.isFinite) _viewport = math.max(_viewport, length.abs());
    }
  }

  // A length with its unit, as flutter_svg reads it; 0 for what it can't read.
  double _length(String? raw) {
    if (raw == null) return 0;
    final unit = switch (raw) {
      _ when raw.endsWith('%') => _viewport / 100,
      _ when raw.contains('pt') => 96 / 72,
      _ when raw.contains('em') => 14.0,
      _ when raw.contains('ex') => 7.0,
      _ => 1.0,
    };
    return _plain(raw) * unit;
  }

  // A number with its unit left out; 0 for what can't be read.
  double _plain(String? raw) {
    if (raw == null) return 0;
    final number = _units.fold(raw, (text, unit) => text.replaceFirst(unit, ''));
    return double.tryParse(number.trim()) ?? 0;
  }

  // Null for a solid line. A round of no length is never done.
  _Round? _round(String? raw, _Round? inherited) {
    if (raw == null || raw.isEmpty) return inherited;
    if (raw == 'none') return null;
    final intervals = [for (final part in raw.split(_separator)) _length(part)];
    if (intervals.every((each) => each == 0)) return inherited;
    if (intervals.any((each) => each < 0)) return (length: 0, count: intervals.length);
    return (length: intervals.fold(0, (sum, each) => sum + each), count: intervals.length);
  }

  _Placing _transform(String? transform) {
    var scale = 1.0;
    var shift = 0.0;
    for (final function in _function.allMatches(transform ?? '')) {
      final arguments = function[2]!.trim();
      // What isn't read here could be any size.
      if (arguments.replaceAll(_argument, '').replaceAll(',', '').trim().isNotEmpty) {
        return (scale: double.infinity, shift: 0);
      }
      final values = [for (final value in _argument.allMatches(arguments)) double.parse(value[1]!)];
      if (values.isEmpty) continue;
      switch (function[1]) {
        case 'translate':
          shift += scale * values.take(2).fold(0, (sum, each) => sum + each.abs());
        case 'rotate' when values.length > 1:
          final y = values.length > 2 ? values[2] : values[1];
          shift += scale * 2 * (values[1].abs() + y.abs());
        case 'scale':
          scale *= math.max(values.first.abs(), values.length > 1 ? values[1].abs() : 0);
        case 'skewX' || 'skewY':
          scale *= 1 + math.tan(values.first).abs();
        case 'matrix' when values.length >= 6:
          final [a, b, c, d, e, f, ...] = values;
          final squares = a * a + b * b + c * c + d * d;
          final area = a * d - b * c;
          final spread = math.sqrt(math.max(0, squares * squares - 4 * area * area));
          shift += scale * (e.abs() + f.abs());
          scale *= math.sqrt((squares + spread) / 2);
      }
    }
    return (scale: scale, shift: shift);
  }

  // Where an element puts what it draws, before any filter.
  _Placing _place(_Element element) {
    final attributes = element.attributes;
    // flutter_svg leaves out a transform on the `<svg>` itself.
    if (element.name == 'svg') {
      final corner = attributes['viewBox']?.split(_separator).take(2) ?? const [];
      return (scale: 1, shift: corner.fold(0, (sum, each) => sum + _plain(each).abs()));
    }
    final own = _transform(attributes['transform']);
    if (element.name != 'use') return own;
    final moved = _length(attributes['x']).abs() + _length(attributes['y']).abs();
    final shift = own.shift + own.scale * moved;
    // flutter_svg may apply a `<use>`'s transform twice.
    return (scale: own.scale * math.max(1, own.scale), shift: shift * (1 + own.scale));
  }

  _Outline _outline(_Element element) {
    double of(String name) => _length(element.attributes[name]).abs();
    double all(List<String> names) => names.fold(0, (sum, name) => sum + of(name));
    final points = element.attributes['points'];
    return switch (element.name) {
      'path' => _pathOutline(element.attributes['d']),
      'polyline' => _pathOutline(points == null ? null : 'M$points'),
      'polygon' => _pathOutline(points == null ? null : 'M${points}z'),
      'rect' => (
        length: 2 * all(['width', 'height']) + 8 * all(['rx', 'ry']),
        reach: all(['x', 'y', 'width', 'height', 'rx', 'ry']),
      ),
      'circle' => (length: 8 * of('r'), reach: all(['cx', 'cy', 'r', 'r'])),
      'ellipse' => (length: 4 * all(['rx', 'ry']), reach: all(['cx', 'cy', 'rx', 'ry'])),
      'line' => (
        length:
            (_length(element.attributes['x2']) - _length(element.attributes['x1'])).abs() +
            (_length(element.attributes['y2']) - _length(element.attributes['y1'])).abs(),
        reach: all(['x1', 'y1', 'x2', 'y2']),
      ),
      _ => (length: 0, reach: 0),
    };
  }

  _Outline _pathOutline(String? data) {
    if (data == null || data.isEmpty) return (length: 0, reach: 0);
    final path = _PathOutline();
    writeSvgPathDataToPath(data, path);
    return (length: path.length, reach: path.reach);
  }

  // The most dashes and gaps along a shape, or infinity when they never end.
  double _pieces(_Outline outline, _Placing placing, _Round round) {
    final length = outline.length * placing.scale;
    if (length == 0) return 0;
    final reach = outline.reach * placing.scale + placing.shift;
    if (!(reach * round.count <= _maxReach * round.length)) return double.infinity;
    // The last round may stop just before its longest dash.
    return length / round.length * round.count + round.count - 1;
  }

  void _walk(
    _Element element, {
    required _Placing placing,
    required _Round? round,
    required double times,
  }) {
    if (++_visits > _maxVisits || !(_count <= _maxDashes)) return;
    final attributes = element.attributes;
    final own = _place(element);
    var repeats = times;
    // Drawn again for each element that points at it.
    if (element.name == 'pattern' || element.name == 'mask') repeats *= _elements;
    var moved = own.shift;
    if (attributes.containsKey('filter')) {
      repeats *= math.max(1, _filterLayers);
      moved += own.scale * _filterShift;
    }
    final inner = (scale: placing.scale * own.scale, shift: placing.shift + placing.scale * moved);
    final dashes = _round(attributes['stroke-dasharray'], round);

    if (dashes != null) _count += _pieces(_outline(element), inner, dashes) * repeats;
    for (final child in element.children) {
      _walk(child, placing: inner, round: dashes, times: repeats);
    }
    final target = element.name == 'use' ? attributes['href'] : null;
    // A reference back to itself draws nothing.
    if (target == null || !_used.add(target)) return;
    for (final each in _byId[target] ?? const <_Element>[]) {
      _walk(each, placing: inner, round: dashes, times: repeats);
    }
    _used.remove(target);
  }
}

// Adds up the lines through each curve's control points, never shorter than the curve.
class _PathOutline extends PathProxy {
  var length = 0.0;
  var reach = 0.0;
  var _x = 0.0;
  var _y = 0.0;
  var _startX = 0.0;
  var _startY = 0.0;

  void _touch(double x, double y) => reach = math.max(reach, x.abs() + y.abs());

  void _to(double x, double y) {
    _touch(x, y);
    final dx = x - _x;
    final dy = y - _y;
    length += math.sqrt(dx * dx + dy * dy);
    _x = x;
    _y = y;
  }

  @override
  void moveTo(double x, double y) {
    _x = _startX = x;
    _y = _startY = y;
    _touch(x, y);
  }

  @override
  void lineTo(double x, double y) => _to(x, y);

  @override
  void cubicTo(double x1, double y1, double x2, double y2, double x3, double y3) {
    _to(x1, y1);
    _to(x2, y2);
    _to(x3, y3);
  }

  @override
  void close() => _to(_startX, _startY);
}
