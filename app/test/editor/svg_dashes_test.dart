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
}
