// Which web SVGs are drawn: ordinary badges, logos and icons, and none that flutter_svg
// would take much time or memory over.
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' show Size;

import 'package:cortexmd/src/editor/web_svg.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';

Uint8List _bytes(String body) => utf8.encode(
  '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" '
  'width="40" height="20" viewBox="0 0 40 20">$body</svg>',
);

const _rect = '<rect width="4" height="4"/>';
const _png = 'data:image/png;base64,iVBORw0KGgo=';

final _light = {
  'a badge, with its logo and link':
      '<title>build: passing</title>'
      '<linearGradient id="s" x2="0" y2="100%"><stop offset="0" stop-color="#bbb" stop-opacity=".1"/>'
      '<stop offset="1" stop-opacity=".1"/></linearGradient>'
      '<clipPath id="r"><rect width="40" height="20" rx="3" fill="#fff"/></clipPath>'
      '<g clip-path="url(#r)"><rect width="20" height="20" fill="#555"/>'
      '<rect width="40" height="20" fill="url(#s)"/></g>'
      '<g fill="#fff" text-anchor="middle" font-family="Verdana,DejaVu Sans,sans-serif" '
      'text-rendering="geometricPrecision" font-size="110">'
      '<image x="5" y="3" width="14" height="14" '
      'xlink:href="data:image/svg+xml;base64,PHN2Zy8+"/>'
      '<text aria-hidden="true" x="200" y="150" fill="#010101" fill-opacity=".3" '
      'transform="scale(.1)" textLength="300">build</text></g>'
      '<a target="_blank" xlink:href="https://ci.example/?a=1&amp;b=2"><rect width="40" '
      'height="20" fill="rgba(0,0,0,0)"/></a>',
  'an older badge, with a mask':
      '<mask id="a"><rect width="40" height="20" rx="3" fill="#fff"/></mask>'
      '<g mask="url(#a)"><path fill="#555" d="M0 0h20v20H0z"/></g>',
  'a logo with its definitions last':
      '<g clip-path="url(#c 1)"><path d="M2,2 h36 v16 H2 Z" fill="url(#g)"/>'
      '<use href="#dot" x="4"/><use xlink:href="#dot" x="9" opacity=".5"/></g>'
      '<defs><symbol id="dot" viewBox="0 0 9 9"><circle r="2"/></symbol>'
      '<radialGradient id="g" gradientTransform="matrix(1 0 0 1 2 3)" xlink:href="#h"/>'
      '<linearGradient id="h"><stop stop-color="rgb(1, 2, 3)"/></linearGradient>'
      '<clipPath id="c 1"><path fill="#fff" d="M0 0h40v20H0z"/></clipPath></defs>',
  'an editor’s file':
      '<!-- Made by hand --><style>.a { fill: red }</style>'
      '<metadata><rdf:RDF><cc:Work rdf:about=""/></rdf:RDF></metadata>'
      '<sodipodi:namedview pagecolor="#ffffff"><inkscape:grid type="xygrid"/></sodipodi:namedview>'
      '<g inkscape:label="Layer 1" inkscape:groupmode="layer" id="layer1">'
      '<path class="a" data-name="b" sodipodi:nodetypes="cc" d="M1 1 2 2" '
      'style="fill:none;stroke:#000000;stroke-width:1px;stroke-dasharray:none;opacity:1"/></g>',
};

final _heavy = {
  // Bitmaps, however they are written.
  'a bitmap': '<image href="$_png"/>',
  'a bitmap under another prefix': '<image other:href="$_png"/>',
  'a bitmap spelled with entities': '<image href="&#100;&#x61;ta:image/png;base64,iVBO"/>',
  'a bitmap beside an SVG': '<image href="data:image/svg+xml;base64,PHN2Zy8+" xlink:href="$_png"/>',
  'a bitmap hidden by a quote': '<image href="https:\' a=" xlink:href=\'$_png\' b=""/>',
  'a bitmap in a definition': '<defs><image id="a" href="$_png"/></defs><use href="#a"/>',
  'a bitmap in what is skipped': '<title><image href="$_png"/></title>',
  'a bitmap behind the XML declaration': '<?xml a="?><!--"?><image href="$_png"/><!-- -->',
  'a bitmap behind the document type': '<!DOCTYPE svg SYSTEM "><!--"><image href="$_png"/><!-- -->',
  // Drawn into bitmaps, or cut up, at sizes the file sets.
  'a pattern': '<pattern id="a" width="4" height="4">$_rect</pattern><rect fill="url(#a)"/>',
  'a filter': '<filter id="a"><feGaussianBlur stdDeviation="9"/></filter>$_rect',
  'dashes': '<path d="M0 0H9" stroke="red" stroke-dasharray="1"/>',
  'dashes in a style': '<path d="M0 0H9" style="stroke:red; stroke-dasharray : 1"/>',
  'dashes under a prefix': '<path d="M0 0H9" inkscape:stroke-dasharray="1"/>',
  'dashes under a script’s name': '<path d="M0 0H9" data-a:stroke-dasharray="1"/>',
  'dashes with an entity': '<path d="M0 0H9" style="stroke-dasharray&#58;1"/>',
  'a blend': '<g style="mix-blend-mode:multiply">$_rect</g>',
  // What each clip shape more would double, however it gets in.
  'a clip of two shapes': '<clipPath id="a">$_rect$_rect</clipPath>',
  'a clip with a shape in a shape':
      '<clipPath id="a"><rect width="4" height="4">$_rect</rect></clipPath>',
  'a clip of a use': '<clipPath id="a"><use href="#b"/></clipPath>',
  // Read by flutter_svg as holding, or being, more than is written.
  'uses of what has no id': '<g>${_rect * 95}</g>${'<use href="#null"/>' * 95}',
  'uses of an id flutter_svg leaves out':
      '<g id="inherit">${_rect * 95}</g>${'<use href="#null"/>' * 95}',
  'layers of what has no id':
      '<g>${'<g opacity=".5"><g opacity=".5"><g opacity=".5">$_rect</g></g></g>' * 8}</g>'
      '${'<use href="#null"/>' * 150}',
  'a long path with no id': '<g><path d="M0 0${'h1' * 7000}"/></g>${'<use href="#null"/>' * 190}',
  'gradients of what has no id':
      '<linearGradient id="a"><stop/><stop offset="1"/></linearGradient>'
      '<g>${'<circle r="9" fill="url(#a)" stroke="url(#a)"/>' * 80}</g>${'<use href="#null"/>' * 80}',
  'a mask with no id': '<g>$_rect</g><g mask="url(#null)">$_rect</g>',
  'a mask with no id, in a style': '<g>$_rect</g><g style="mask: url(#null)">$_rect</g>',
  'a clip with no id': '<clipPath>$_rect</clipPath><g clip-path="url(#null)">$_rect</g>',
  'a use of an unknown id': '<use href="#a"/>',
  'a use of an id with a space': '<g id="a"/><use href="# a"/>',
  'a use of an empty id': '<g id=""/><use href="#"/>',
  'a clip of an empty id': '<clipPath id="">$_rect</clipPath><g clip-path="url(#)">$_rect</g>',
  'a mask of a quoted id': '<mask id="a">$_rect</mask><g mask="url(\'#a\')">$_rect</g>',
  'a symbol without an end': '${'<use href="#a"/>' * 60}<symbol id="a"/>${_rect * 60}',
  'a mask without an end': '${'<use href="#a"/>' * 60}<mask id="a"/>${_rect * 60}',
  'a clip without an end': '<g><clipPath id="a"/>$_rect$_rect</g><g clip-path="url(#a)">$_rect</g>',
  // Not known.
  'an unknown element': '<foreignObject/>',
  'an unknown attribute': '<rect onclick="a()"/>',
  'an unknown function': '<rect fill="color-mix(in srgb, red, blue)"/>',
  'an element in other letters': '<IMAGE href="$_png"/>',
  'an element of a prefix': '<svg:image href="$_png"/>',
  'two of one id': '<g id="a"/><g id="a"/>',
  'an id in a style': '<g style="id:a"/>',
  'an entity in an id': '<g id="&#97;"/>',
  // Not well formed.
  'an unclosed element': '<g>',
  'a stray end': '</g>',
  'an unquoted value': '<rect width=4/>',
};

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  for (final MapEntry(key: name, value: body) in _light.entries) {
    test('$name is drawn', () async {
      expect(isLightSvg(_bytes(body)), isTrue);
      final drawn = await vg.loadPicture(SvgBytesLoader(_bytes(body)), null);
      expect(drawn.size, const Size(40, 20));
      drawn.picture.dispose();
    });
  }

  for (final MapEntry(key: name, value: body) in _heavy.entries) {
    test('$name is refused', () => expect(isLightSvg(_bytes(body)), isFalse));
  }

  test('a file with its own definitions, or no svg at its root, is refused', () {
    final svg = utf8.decode(_bytes(_rect));
    bool light(String text) => isLightSvg(utf8.encode(text));
    expect(light('\ufeff<?xml version="1.0"?>\n<!DOCTYPE svg PUBLIC "a" "b">\n$svg\n'), isTrue);
    expect(light('<!DOCTYPE svg [<!ENTITY a "b">]>$svg'), isFalse);
    expect(light('$svg$svg'), isFalse);
    expect(light('<g>$svg</g>'), isFalse);
    expect(light(''), isFalse);
  });

  // The largest that passes, and one more.
  void atMost(String what, int most, String Function(int count) body) => test('$what: $most', () {
    expect(isLightSvg(_bytes(body(most))), isTrue);
    expect(isLightSvg(_bytes(body(most + 1))), isFalse);
  });

  // The svg itself is one element.
  atMost('elements', 199, (count) => _rect * count);
  atMost('nested groups', 31, (count) => '${'<g>' * count}${'</g>' * count}');
  atMost(
    'nested translucent groups',
    4,
    (count) => '${'<g opacity=".5">' * count}${'</g>' * count}',
  );
  atMost('translucent groups', 32, (count) => '<g opacity=".5"/>' * count);
  // Each group in a translucent one is drawn as one too.
  atMost(
    'groups in one with a translucent fill',
    3,
    (count) => '<g fill="#0008">${'<g>' * count}${'</g>' * count}</g>',
  );
  atMost(
    'nested masks',
    2,
    (count) => '<mask id="m">$_rect</mask>${'<g mask="url(#m)">' * count}${'</g>' * count}',
  );
  atMost(
    'gradient stops',
    32,
    (count) => '<linearGradient id="a">${'<stop offset="0"/>' * count}</linearGradient>',
  );
  // 67 of the 16,384 characters are the svg's own, and one is the h.
  atMost('characters of a path', 16316, (count) => '<path d="${'M0 0'.padRight(count)}h"/>');
  // Five elements stand once, and each use adds six.
  atMost(
    'uses of a group',
    32,
    (count) => '<g id="a">${_rect * 4}</g>${'<use href="#a"/>' * count}',
  );
  atMost(
    'uses of a clip',
    15,
    (count) =>
        '<clipPath id="a"><path d="M0 0${'h1' * 500}"/></clipPath>'
        '${'<g clip-path="url(#a)"/>' * count}',
  );

  test('references that multiply or go in a circle are refused, at once', () {
    final chain = [
      for (var at = 0; at < 60; at++)
        '<g id="a$at"><use href="#a${at + 1}"/><use href="#a${at + 1}"/></g>',
    ];
    for (final body in [
      chain.join(),
      chain.reversed.join(),
      '<g id="a"><use href="#a"/></g>',
      '<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g>',
      '<mask id="a"><g mask="url(#a)"/></mask>',
    ]) {
      expect(isLightSvg(_bytes(body)), isFalse, reason: body);
    }
  });

  test('a file made to hold up the check is read quickly', () {
    final watch = Stopwatch()..start();
    for (final body in ['<g>', '<g a="', '<g ', ' ', '<!--', '<g a="b"', '<g id="a" ', '<g/>']) {
      isLightSvg(_bytes(body * ((maxSvgBytes - 200) ~/ body.length)));
    }
    expect(watch.elapsed, lessThan(const Duration(seconds: 5)));
  });
}
