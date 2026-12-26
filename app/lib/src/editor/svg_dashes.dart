// Whether a stored SVG asks for more dashes than can be drawn. flutter_svg cuts every
// dashed line into its pieces, so a few bytes can take gigabytes. Only that is checked
// here, read with the same XML and path readers, and every length is an upper bound.
// Follows vector_graphics_compiler 1.3.8.
import 'dart:math' as math;

import 'package:cortexmd/src/editor/svg_dash_round.dart';
import 'package:cortexmd/src/editor/svg_outline.dart';
import 'package:cortexmd/src/editor/svg_transform.dart';
import 'package:xml/xml_events.dart';

const _maxDashes = 100000;
// Lines that curves are split into to measure them, once and again after each dash.
const _maxMeasuring = 2e7;
// Elements looked at, counting what each `<use>` brings in again.
const _maxVisits = 200000;

const _units = ['rem', 'em', 'ex', 'px', 'pt', '%'];

final _separator = RegExp(r'[ ,]+');

// What is inside these, flutter_svg gives to the group around them.
const _leaves = {
  'path',
  'line',
  'polyline',
  'polygon',
  'rect',
  'circle',
  'ellipse',
  'use',
  'image',
};

// Written empty, these take in what follows them in flutter_svg.
const _swallowing = {'symbol', 'mask', 'clipPath'};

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
    // Each open tag, and what takes in the elements inside it.
    final open = [(tag: '', parent: _root)];
    // Whether an empty element takes in the shapes after it.
    var swallowing = false;
    // Open symbol, mask and clipPath tags, counted as `open` is slow to search.
    var around = 0;
    for (final event in parseEvents(svg)) {
      if (event is XmlStartElementEvent) {
        final element = _Element(event.localName, _attributes(event));
        final parent = open.last.parent;
        parent.children.add(element);
        if (swallowing && _leaves.contains(event.name)) _unreadable = true;
        if (!event.isSelfClosing) {
          open.add((tag: event.name, parent: _leaves.contains(event.name) ? parent : element));
          if (_swallowing.contains(event.name)) around++;
        } else if (_swallowing.contains(event.name)) {
          // Unused and outside the others, an empty symbol or mask draws nothing.
          swallowing |=
              event.name == 'clipPath' || element.attributes.containsKey('id') || around > 0;
        }
        _register(element);
      } else if (event is XmlEndElementEvent) {
        // flutter_svg counts or ignores a stray end tag, depending on where it is.
        if (open.length > 1 && open.last.tag == event.name) {
          open.removeLast();
          if (_swallowing.contains(event.name)) around--;
        } else {
          _unreadable = true;
        }
      }
    }
  }

  final _root = _Element('', const {});
  final _byId = <String, List<_Element>>{};
  final _used = <String>{};
  // What percentages are of, at most.
  var _viewport = 0.0;
  var _dashed = false;
  // Nested in a way that can't be followed; only matters if dashed.
  var _unreadable = false;
  var _elements = 0;
  var _filterLayers = 0;
  // The furthest a filter can move what it draws.
  var _filterShift = 0.0;
  // Read once each, as every use of an element asks for them again.
  final _rounds = <String, SvgDashRound?>{};
  final _placings = <_Element, SvgPlacing>{};
  final _outlines = <_Element, SvgOutline>{};
  var _visits = 0;
  var _count = 0.0;
  var _measuring = 0.0;

  bool get tooMany {
    if (!_dashed) return false;
    if (_unreadable) return true;
    _walk(_root, placing: (scale: 1, shift: 0), round: null, times: 1);
    return _isOver;
  }

  bool get _isOver =>
      _visits > _maxVisits || !(_count <= _maxDashes) || !(_measuring <= _maxMeasuring);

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

  // Null for a solid line.
  SvgDashRound? _round(String? raw, SvgDashRound? inherited) {
    if (raw == null || raw.isEmpty) return inherited;
    if (raw == 'none') return null;
    final own = _rounds.putIfAbsent(raw, () {
      final dashes = [for (final part in raw.split(_separator)) _length(part)];
      return dashes.every((each) => each == 0) ? null : SvgDashRound(dashes);
    });
    return own ?? inherited;
  }

  // Where an element puts what it draws, before any filter.
  SvgPlacing _place(_Element element) {
    final attributes = element.attributes;
    // flutter_svg leaves out a transform on the `<svg>` itself.
    if (element.name == 'svg') {
      final corner = attributes['viewBox']?.split(_separator).take(2) ?? const [];
      return (scale: 1, shift: corner.fold(0, (sum, each) => sum + _plain(each).abs()));
    }
    final own = readSvgTransform(attributes['transform'] ?? '');
    if (element.name != 'use') return own;
    final moved = _length(attributes['x']).abs() + _length(attributes['y']).abs();
    final shift = own.shift + own.scale * moved;
    // flutter_svg may apply a `<use>`'s transform twice.
    return (scale: own.scale * math.max(1, own.scale), shift: shift * (1 + own.scale));
  }

  // Round shapes and corners are counted as the four curves flutter_svg draws them with.
  SvgOutline _outline(_Element element) {
    double of(String name) => _length(element.attributes[name]).abs();
    double all(List<String> names) => names.fold(0, (sum, name) => sum + of(name));
    final points = element.attributes['points'];
    // A radius left out is as long as the other.
    final corner =
        of(element.attributes.containsKey('rx') ? 'rx' : 'ry') +
        of(element.attributes.containsKey('ry') ? 'ry' : 'rx');
    return switch (element.name) {
      'path' => svgPathOutline(element.attributes['d']),
      'polyline' => svgPathOutline(points == null ? null : 'M$points'),
      'polygon' => svgPathOutline(points == null ? null : 'M${points}z'),
      'rect' => (
        // Corners may be larger than the sides, which are then drawn back over them.
        length: 2 * all(['width', 'height']) + 9.2 * corner,
        reach: all(['x', 'y', 'width', 'height']) + corner,
        curves: 4,
        longestCurve: corner,
      ),
      'circle' => (
        length: 9.2 * of('r'),
        reach: all(['cx', 'cy', 'r', 'r']),
        curves: 4,
        longestCurve: 2 * of('r'),
      ),
      'ellipse' => (
        length: 5.2 * all(['rx', 'ry']),
        reach: all(['cx', 'cy', 'rx', 'ry']),
        curves: 4,
        longestCurve: all(['rx', 'ry']),
      ),
      'line' => (
        length:
            (_length(element.attributes['x2']) - _length(element.attributes['x1'])).abs() +
            (_length(element.attributes['y2']) - _length(element.attributes['y1'])).abs(),
        reach: all(['x1', 'y1', 'x2', 'y2']),
        curves: 0,
        longestCurve: 0,
      ),
      _ => noOutline,
    };
  }

  // Adds a shape as drawn with whichever of its dashes cut it into more pieces.
  void _add(_Element shape, SvgPlacing placing, Set<SvgDashRound> rounds, double times) {
    final outline = _outlines.putIfAbsent(shape, () => _outline(shape));
    if (outline.length == 0) return;
    final length = outline.length * placing.scale;
    final reach = outline.reach * placing.scale + placing.shift;
    final pieces = rounds
        .map((round) => round.piecesAlong(length, reach: reach))
        .fold(0.0, math.max);
    _count += pieces * times;
    if (outline.curves == 0) return;
    // Measuring a curve takes about as many lines as the square root of its length.
    final perCurve = math.sqrt(outline.longestCurve * placing.scale);
    _measuring += (pieces + outline.curves) * perCurve * times;
  }

  // `replacing` are the dashes of a `<use>` that points straight at the element. A shape is
  // drawn with those, while what is inside a group keeps its own.
  void _walk(
    _Element element, {
    required SvgPlacing placing,
    required SvgDashRound? round,
    required double times,
    SvgDashRound? replacing,
  }) {
    _visits++;
    if (_isOver) return;
    final attributes = element.attributes;
    final own = _placings.putIfAbsent(element, () => _place(element));
    var repeats = times;
    // Drawn again for each element that points at it.
    if (element.name == 'pattern' || element.name == 'mask') repeats *= _elements;
    var moved = own.shift;
    if (attributes.containsKey('filter')) {
      repeats *= math.max(1, _filterLayers);
      moved += own.scale * _filterShift;
    }
    final inner = (
      scale: svgScales(placing.scale, own.scale),
      shift: placing.shift + placing.scale * moved,
    );
    final dashes = _round(attributes['stroke-dasharray'], round);

    final rounds = {?dashes, ?replacing};
    if (rounds.isNotEmpty) _add(element, inner, rounds, repeats);
    for (final child in element.children) {
      _walk(child, placing: inner, round: dashes, times: repeats);
    }
    final target = element.name == 'use' ? attributes['href'] : null;
    // A reference back to itself draws nothing.
    if (target == null || !_used.add(target)) return;
    for (final each in _byId[target] ?? const <_Element>[]) {
      _walk(each, placing: inner, round: dashes, times: repeats, replacing: dashes);
    }
    _used.remove(target);
  }
}
