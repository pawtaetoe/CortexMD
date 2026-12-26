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

final _number = RegExp(r'[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?');
final _function = RegExp(r'([a-zA-Z]+)\s*\(([^)]*)\)');
final _separator = RegExp(r'[ ,]+');

class _Element {
  _Element(this.name, this.attributes);

  final String name;
  final Map<String, String> attributes;
  final children = <_Element>[];
}

bool hasTooManyDashes(String svg) => svg.contains('stroke-dasharray') && _Dashes(svg).tooMany;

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
  var _elements = 0;
  var _filterLayers = 0;
  var _visits = 0;
  var _count = 0.0;

  bool get tooMany {
    _walk(_root, scale: 1, interval: null, times: 1);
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
    if (element.name == 'feMergeNode') _filterLayers++;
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
    final number = [
      'rem',
      'em',
      'ex',
      'px',
      'pt',
      '%',
    ].fold(raw, (text, suffix) => text.replaceFirst(suffix, ''));
    return (double.tryParse(number.trim()) ?? 0) * unit;
  }

  // The mean length of a dash or gap: 0 for a solid line, negative for one never done.
  double _interval(String raw) {
    if (raw == 'none' || raw.isEmpty) return 0;
    final intervals = [for (final part in raw.split(_separator)) _length(part)];
    if (intervals.any((each) => each < 0)) return -1;
    return intervals.fold(0.0, (sum, each) => sum + each) / intervals.length;
  }

  // The most a `transform` can stretch a line.
  double _stretch(String? transform) {
    var stretch = 1.0;
    for (final function in _function.allMatches(transform ?? '')) {
      final values = [
        for (final value in _number.allMatches(function[2]!)) double.parse(value[0]!),
      ];
      if (values.isEmpty) continue;
      switch (function[1]) {
        case 'scale':
          stretch *= math.max(values.first.abs(), values.length > 1 ? values[1].abs() : 0);
        case 'skewX' || 'skewY':
          stretch *= 1 + math.tan(values.first).abs();
        case 'matrix' when values.length == 6:
          final [a, b, c, d, _, _] = values;
          final squares = a * a + b * b + c * c + d * d;
          final area = a * d - b * c;
          final spread = math.sqrt(math.max(0, squares * squares - 4 * area * area));
          stretch *= math.sqrt((squares + spread) / 2);
      }
    }
    return stretch;
  }

  // The length of a shape's outline, or more.
  double _outline(_Element element) {
    double of(String name) => _length(element.attributes[name]).abs();
    final points = element.attributes['points'];
    return switch (element.name) {
      'path' => _pathLength(element.attributes['d']),
      'polyline' => _pathLength(points == null ? null : 'M$points'),
      'polygon' => _pathLength(points == null ? null : 'M${points}z'),
      'rect' => 2 * (of('width') + of('height')) + 8 * (of('rx') + of('ry')),
      'circle' => 8 * of('r'),
      'ellipse' => 4 * (of('rx') + of('ry')),
      'line' =>
        (_length(element.attributes['x2']) - _length(element.attributes['x1'])).abs() +
            (_length(element.attributes['y2']) - _length(element.attributes['y1'])).abs(),
      _ => 0,
    };
  }

  double _pathLength(String? data) {
    if (data == null || data.isEmpty) return 0;
    final path = _PathLength();
    writeSvgPathDataToPath(data, path);
    return path.length;
  }

  void _walk(
    _Element element, {
    required double scale,
    required double? interval,
    required double times,
  }) {
    if (++_visits > _maxVisits || !(_count <= _maxDashes)) return;
    final attributes = element.attributes;
    final used = element.name == 'use';
    var stretch = _stretch(attributes['transform']);
    // flutter_svg may apply a `<use>`'s transform twice.
    if (used) stretch *= math.max(1, stretch);
    final inner = scale * stretch;
    final dashes = switch (attributes['stroke-dasharray']) {
      final raw? => _interval(raw),
      null => interval,
    };
    var repeats = times;
    // Drawn again for each element that points at it.
    if (element.name == 'pattern' || element.name == 'mask') repeats *= _elements;
    if (attributes.containsKey('filter')) repeats *= math.max(1, _filterLayers);

    if (dashes != null && dashes != 0) {
      final length = _outline(element) * inner * repeats;
      if (length != 0) _count += dashes < 0 ? double.infinity : length / dashes;
    }
    for (final child in element.children) {
      _walk(child, scale: inner, interval: dashes, times: repeats);
    }
    final target = used ? attributes['href'] : null;
    // A reference back to itself draws nothing.
    if (target == null || !_used.add(target)) return;
    for (final each in _byId[target] ?? const <_Element>[]) {
      _walk(each, scale: inner, interval: dashes, times: repeats);
    }
    _used.remove(target);
  }
}

// Adds up the lines through each curve's control points, never shorter than the curve.
class _PathLength extends PathProxy {
  var length = 0.0;
  var _x = 0.0;
  var _y = 0.0;
  var _startX = 0.0;
  var _startY = 0.0;

  void _to(double x, double y) {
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
