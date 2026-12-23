// Which SVGs from the web are safe to hand to flutter_svg. It reads a file whole and draws
// what it asks for at any size, so a few bytes can take gigabytes. What is known to be
// cheap is listed here, as badges, logos and icons use it, and everything else is refused.
// Follows vector_graphics_compiler 1.3.8: names are matched as it matches them, elements by
// their full name and attributes by the part after the prefix.
import 'dart:convert';
import 'dart:typed_data';

// Set so the slowest file found that passes draws within a second at the note's width.
const maxSvgBytes = 256 * 1024;
// These count what a `<use>`, mask or clip brings in, every time it does.
const _maxElements = 200;
const _maxData = 16 * 1024;
const _maxDepth = 32;
// Each layer is a bitmap as large as the drawing; so many at once, and in all.
const _maxNestedLayers = 4;
const _maxLayers = 32;
const _maxStops = 32;

const _shapes = {'path', 'rect', 'circle', 'ellipse', 'line', 'polyline', 'polygon'};
const _gradients = {'linearGradient', 'radialGradient'};
const _groups = {'svg', 'g', 'a', 'defs', 'symbol', 'mask', 'use'};
const _drawn = {
  ..._shapes,
  ..._gradients,
  ..._groups,
  'clipPath',
  'stop',
  'text',
  'tspan',
  'image',
};
// Without an end tag, as `<symbol/>`, flutter_svg takes what follows as inside them.
const _needsEnd = {'symbol', 'mask', 'clipPath'};
// flutter_svg skips these with all they hold.
const _skipped = {'title', 'desc', 'metadata', 'style', 'script', 'sodipodi:namedview'};

const _name = r'[A-Za-z_][\w.-]*(?::[A-Za-z_][\w.-]*)?';
const _pair = '($_name)\\s*=\\s*("[^"<]*"|\'[^\'<]*\')';
// Its own end isn't in it, or flutter_svg would read on where this stops.
const _quoted = '(?:"[^"<>?]*"|\'[^\'<>?]*\')';
// A comment, CDATA, the XML declaration, a document type without definitions, an end tag
// (1), a start tag (2, its attributes 3, `/` 6) or text (7).
final _token = RegExp(
  r'<!--[\s\S]*?-->|<!\[CDATA\[[\s\S]*?\]\]>'
  '|<\\?xml(?:\\s+$_name\\s*=\\s*$_quoted)*\\s*\\?>'
  '|<!DOCTYPE\\s+$_name(?:\\s+(?:PUBLIC|SYSTEM|$_quoted))*\\s*>'
  '|</($_name)\\s*>|<($_name)((?:\\s+$_pair)*)\\s*(/?)>|([^<]+)',
);
final _attribute = RegExp(_pair);

// No value has an entity, which could spell anything, or a function not named here.
RegExp _whole(String pattern) => RegExp('^(?:$pattern)\$', caseSensitive: false);
final _plain = _whole('[^&():;]*');
final _path = _whole(r'[\w\s.,+-]*');
final _transform = _whole(r'[\w\s.,+()-]*');
final _opaque = _whole(r'[a-z]*|#[\da-f]{3}|#[\da-f]{6}|rgb\([^&(),/]*,[^&(),/]*,[^&(),/]*\)');
final _colour = _whole(r'[a-z]*|#[\da-f]{3,8}|(?:rgb|hsl)a?\([^&()]*\)|url\(#[^&()]+\)');
final _reference = _whole(r'none|url\(#([^&()]+)\)');
final _none = _whole('none');
final _anything = _whole(r'[\s\S]*');
final _target = _whole('#([^&()]+)');
final _svgData = _whole(r'data:image/svg\+xml;[^&]*');

final _checked = <String, RegExp>{
  for (final name in [
    'x', 'y', 'x1', 'y1', 'x2', 'y2', 'dx', 'dy', 'cx', 'cy', 'r', 'rx', 'ry', 'fx', 'fy', //
    'width', 'height', 'viewBox', 'offset', 'gradientUnits', 'spreadMethod', 'id', //
    'opacity', 'fill-opacity', 'fill-rule', 'clip-rule', 'stop-opacity', 'stroke-opacity', //
    'stroke-width', 'stroke-linecap', 'stroke-linejoin', 'stroke-miterlimit', //
    'stroke-dashoffset', 'font-family', 'font-size', 'font-weight', 'text-anchor', //
    'text-decoration', 'text-decoration-color', 'text-decoration-style', 'mask-type', //
    'display', 'visibility',
  ])
    name: _plain,
  for (final name in ['d', 'points']) name: _path,
  for (final name in ['transform', 'gradientTransform']) name: _transform,
  for (final name in ['fill', 'stroke', 'color', 'stop-color']) name: _colour,
  for (final name in ['clip-path', 'mask']) name: _reference,
  for (final name in ['stroke-dasharray', 'filter']) name: _none,
  // Not read by flutter_svg.
  for (final name in [
    'xmlns', 'xlink', 'svg', 'inkscape', 'sodipodi', 'dc', 'cc', 'rdf', 'serif', 'sketch', //
    'version', 'baseProfile', 'space', 'lang', 'base', 'class', 'role', 'type', 'target', //
    'rel', 'title', 'focusable', 'tabindex', 'enable-background', 'preserveAspectRatio', //
    'clipPathUnits', 'maskUnits', 'maskContentUnits', 'pathLength', 'overflow', 'textLength', //
    'lengthAdjust', 'dominant-baseline', 'alignment-baseline', 'baseline-shift', 'font', //
    'font-style',
    'font-variant',
    'font-variant-ligatures',
    'font-stretch',
    'letter-spacing',
    'word-spacing', //
    'line-height', 'text-rendering', 'text-align', 'text-transform', 'text-indent', //
    'block-progression',
    'text-decoration-line',
    'white-space',
    'writing-mode',
    'direction',
    'shape-rendering',
    'image-rendering', //
    'color-rendering', 'color-interpolation', 'color-interpolation-filters', 'isolation', //
    'vector-effect',
    'paint-order',
    'marker',
    'marker-start',
    'marker-mid',
    'marker-end',
    'solid-color',
    'solid-opacity',
    'cursor', //
    'pointer-events', 'label', 'groupmode', 'connector-curvature', 'nodetypes', 'docname', //
    'collect',
    'transform-center-x',
    'transform-center-y',
    'export-filename',
    'export-xdpi',
    'export-ydpi',
    'insensitive', //
    '-inkscape-font-specification', '-inkscape-stroke',
  ])
    name: _anything,
};
final _forScripts = RegExp(r'^(?:data|aria)-[\w.-]*$');

class _Element {
  _Element(this.name, {this.skipped = false});

  final String name;
  final bool skipped;
  final children = <_Element>[];
  // The ids of what `<use>`, masks and clips bring in here.
  final brings = <String>[];
  // The characters of its values and text.
  var size = 0;
  // Bitmaps drawing it takes: two for a mask, and one for a group not opaque, as it and the
  // groups inside it then are each drawn.
  var masks = 0;
  var translucent = false;
}

// Whether flutter_svg can draw `bytes` without taking much time or memory.
// - What isn't read here just as flutter_svg reads it is refused, so nothing is hidden.
// - One pass over the file, then one over what it draws, which stops at the first limit
//   passed. References in a circle are stopped by the depth.
// - A `<use>`, mask or clip of an id not in the file is refused. So is one of `null`, the
//   id flutter_svg gives the elements without one.
bool isLightSvg(Uint8List bytes) {
  if (bytes.length > maxSvgBytes) return false;
  final svg = utf8.decode(bytes, allowMalformed: true);
  final byId = <String, _Element>{};
  final document = _Element('');
  final open = [document];

  bool attribute(_Element element, String name, String text) {
    final value = text.trim();
    if (name == 'href') {
      if (element.name == 'a') return true;
      if (element.name == 'image') return _svgData.hasMatch(value);
      final target = _target.firstMatch(value);
      if (target == null) return false;
      if (element.name == 'use') element.brings.add(target[1]!);
      return element.name == 'use' || _gradients.contains(element.name);
    }
    if (_forScripts.hasMatch(name)) return true;
    if (!(_checked[name]?.hasMatch(value) ?? false)) return false;
    element.size += value.length;
    switch (name) {
      case 'id' when value.isNotEmpty:
        // flutter_svg may take either of two.
        if (byId.containsKey(value)) return false;
        byId[value] = element;
      case 'mask' || 'clip-path':
        if (_reference.firstMatch(value)!.group(1) case final target?) {
          element.brings.add(target);
          if (name == 'mask') element.masks++;
        }
      case 'opacity' || 'fill-opacity' when value != '1':
      case 'fill' || 'color' when !_opaque.hasMatch(value) && !value.startsWith('url'):
        element.translucent = true;
    }
    return true;
  }

  bool attributes(_Element element, String source) {
    for (final pair in _attribute.allMatches(source)) {
      final name = pair[1]!.split(':').last;
      final value = pair[2]!.substring(1, pair[2]!.length - 1);
      if (name != 'style') {
        if (!attribute(element, name, value)) return false;
        continue;
      }
      for (final property in value.split(';')) {
        if (property.trim().isEmpty) continue;
        final parts = property.split(':');
        final named = parts[0].trim();
        if (parts.length != 2 || named == 'id' || named == 'href') return false;
        if (!attribute(element, named, parts[1])) return false;
      }
    }
    return true;
  }

  // Whether `name` may stand in `parent`. Clips are one shape, as each one more can double
  // what they clip, and shapes hold none, as flutter_svg draws those beside them.
  bool fits(_Element parent, String name) => switch (parent.name) {
    '' => name == 'svg' && parent.children.isEmpty,
    'clipPath' => _shapes.contains(name) && parent.children.isEmpty,
    _ when _gradients.contains(parent.name) => name == 'stop' && parent.children.length < _maxStops,
    _ when parent.skipped => !_drawn.contains(name),
    _ when _skipped.contains(name) => true,
    'stop' || 'image' || 'use' => false,
    final holder => _drawn.contains(name) && !_shapes.contains(holder),
  };

  for (var at = 0; at < svg.length;) {
    final token = _token.matchAsPrefix(svg, at);
    if (token == null) return false;
    at = token.end;
    if (token[1] case final name?) {
      if (open.removeLast().name != name) return false;
    } else if (token[2] case final name?) {
      final parent = open.last;
      if (!fits(parent, name)) return false;
      final element = _Element(name, skipped: !_drawn.contains(name));
      if (!element.skipped && !attributes(element, token[3]!)) return false;
      parent.children.add(element);
      if (token[6]!.isEmpty) {
        open.add(element);
      } else if (_needsEnd.contains(name)) {
        return false;
      }
    } else if (token[7] != null || token[0]!.startsWith('<![')) {
      if (!open.last.skipped) open.last.size += token[0]!.length;
    }
  }
  if (open.length > 1 || document.children.isEmpty) return false;

  var elements = 0;
  var data = 0;
  var layers = 0;
  bool draws(_Element element, int depth, int above, bool translucent) {
    final clear = translucent || element.translucent;
    final own = element.masks * 2 + (clear && _groups.contains(element.name) ? 1 : 0);
    elements++;
    data += element.size;
    layers += own;
    return elements <= _maxElements &&
        data <= _maxData &&
        depth <= _maxDepth &&
        layers <= _maxLayers &&
        above + own <= _maxNestedLayers &&
        element.children.every((child) => draws(child, depth + 1, above + own, clear)) &&
        element.brings.every((id) {
          final target = id == 'null' ? null : byId[id];
          return target != null && draws(target, depth + 1, above + own, clear);
        });
  }

  return draws(document.children.single, 1, 0, false);
}
