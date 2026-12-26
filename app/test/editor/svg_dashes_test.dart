// How many dashes a stored SVG may ask for: 100,000, counted from its coordinates.
import 'package:cortexmd/src/editor/svg_dashes.dart';
import 'package:flutter_test/flutter_test.dart';

String _svg(String body) =>
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 1000">$body</svg>';

String _line(int length, [String extra = 'stroke-dasharray="1"']) =>
    '<path d="M0 0H$length" stroke="#000" $extra/>';

bool _tooMany(String body) => hasTooManyDashes(_svg(body));

void main() {
  test('100,000 dashes are drawn, and one more is not', () {
    expect(_tooMany(_line(100000)), isFalse);
    expect(_tooMany(_line(100001)), isTrue);
  });

  test('a long line with no dashes is drawn', () {
    expect(_tooMany(_line(9000000, '')), isFalse);
    expect(_tooMany(_line(9000000, 'stroke-dasharray="none"')), isFalse);
  });

  test('only dashed lines are counted', () {
    expect(_tooMany('${_line(9000000, '')}${_line(10, 'stroke-dasharray="4 2"')}'), isFalse);
  });

  test('a dotted line counts by its mean, not its zero', () {
    expect(_tooMany(_line(1000, 'stroke-dasharray="0 5"')), isFalse);
    expect(_tooMany(_line(300000, 'stroke-dasharray="0 5"')), isTrue);
  });

  test('a negative dash is never drawn', () {
    expect(_tooMany(_line(10, 'stroke-dasharray="-1 2"')), isTrue);
  });

  test('dashes in a style, or from a group, are counted', () {
    expect(_tooMany(_line(200000, 'style="stroke-dasharray: 1"')), isTrue);
    expect(_tooMany('<g stroke-dasharray="1">${_line(200000, '')}</g>'), isTrue);
  });

  test('transforms stretch and shrink what is counted', () {
    for (final transform in ['scale(1000)', 'matrix(1000 0 0 1000 0 0)']) {
      expect(_tooMany('<g transform="$transform">${_line(200)}</g>'), isTrue);
    }
    expect(_tooMany('<g transform="translate(0 9) scale(0.1,-0.1)">${_line(900000)}</g>'), isFalse);
  });

  test('every use of a line counts it again', () {
    final uses = '<use href="#a"/>' * 20;
    expect(_tooMany('<defs>${_line(10000, 'id="a"')}</defs>'), isFalse);
    expect(
      _tooMany('<defs><path id="a" d="M0 0H10000"/></defs><g stroke-dasharray="1">$uses</g>'),
      isTrue,
    );
  });

  test('uses that bring in uses end in a refusal', () {
    final levels = [
      for (var level = 1; level < 10; level++)
        '<g id="l$level">${'<use href="#l${level - 1}"/>' * 10}</g>',
    ].join();
    expect(
      _tooMany('<defs><g id="l0"/>$levels</defs><use href="#l9" stroke-dasharray="1"/>'),
      isTrue,
    );
  });

  test('arcs and basic shapes are measured', () {
    expect(_tooMany('<path d="M0 0A99999 99999 0 1 1 1 1" stroke-dasharray="1"/>'), isTrue);
    expect(_tooMany('<circle r="100000" stroke-dasharray="1"/>'), isTrue);
    expect(_tooMany('<rect width="90000" height="90000" stroke-dasharray="1"/>'), isTrue);
    expect(_tooMany('<rect width="100%" height="100%" stroke-dasharray="4 2"/>'), isFalse);
  });

  test('a style written with character codes is counted', () {
    const style = 'style="stroke-dash&#97;rray:1"';
    expect(_tooMany(_line(100000, style)), isFalse);
    expect(_tooMany(_line(200000, style)), isTrue);
  });

  test('a drawing with no dashes is never refused, whatever its size', () {
    expect(_tooMany('<text>&amp;</text>${'<g/>' * 200001}'), isFalse);
  });

  test('short dashes before a long one are counted at every line', () {
    // 2002 dashes and gaps, of which each line reaches the first 2000.
    final dashes = 'stroke-dasharray="${'1 ' * 2000}1000000000 1"';
    expect(_tooMany(_line(2000, dashes) * 40), isFalse);
    expect(_tooMany(_line(2000, dashes) * 60), isTrue);
  });

  test('dashes that are all zero leave the ones around them', () {
    expect(
      _tooMany('<g stroke-dasharray="1">${_line(200000, 'stroke-dasharray="0"')}</g>'),
      isTrue,
    );
  });

  test('a transform reads its units as flutter_svg does', () {
    String scaled(String scale) => '<g transform="scale($scale)">${_line(4)}</g>';
    expect(_tooMany(scaled('2px')), isFalse);
    expect(_tooMany(scaled('2px -2px')), isFalse);
    expect(_tooMany(scaled('100000px, 1')), isTrue);
    expect(_tooMany(scaled('1px0em0ex0pt0%0')), isTrue);
    expect(_tooMany(scaled('Infinity')), isTrue);
  });

  test('a transform on the svg itself shrinks nothing', () {
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9" transform="scale(0.1)">';
    expect(hasTooManyDashes('$svg${_line(200000)}</svg>'), isTrue);
  });

  group('a dashed line too far away for its dashes to add up is refused', () {
    const far = '100000000000000000';
    final line = _line(100);
    for (final (name, body) in [
      ('by its path', '<path d="M$far 0h100" stroke-dasharray="1"/>'),
      ('by its shape', '<rect x="$far" width="9" height="9" stroke-dasharray="1"/>'),
      ('by translate', '<g transform="translate($far)">$line</g>'),
      ('by matrix', '<g transform="matrix(1 0 0 1 0 $far)">$line</g>'),
      ('by rotate', '<g transform="rotate(90 $far 0)">$line</g>'),
      (
        'by use',
        '<defs>${_line(100, 'id="a" stroke-dasharray="1"')}</defs><use href="#a" x="$far"/>',
      ),
      ('by a filter', '<filter id="f"><feOffset dx="$far"/></filter><g filter="url(#f)">$line</g>'),
    ]) {
      test(name, () => expect(_tooMany(body), isTrue));
    }

    test('by the view box', () {
      final svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="$far 0 9 9">$line</svg>';
      expect(hasTooManyDashes(svg), isTrue);
    });

    test('but not a solid one, or one at map coordinates', () {
      expect(_tooMany('<g transform="translate($far)">${_line(100, '')}</g>'), isFalse);
      expect(_tooMany('<path d="M20000000 6000000h1000" stroke-dasharray="0.1"/>'), isFalse);
    });
  });
}
