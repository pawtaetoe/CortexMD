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
    // About 143,000 long: four sides of 20,000 back over its corners, and a circle of 10,000.
    expect(_tooMany('<rect rx="10000" stroke-dasharray="1"/>'), isTrue);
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

  test('only the dashes that fit in the last round are counted', () {
    // Dashes end at 10, 12, 14 and 16, and a fifth is cut short at 17.
    final line = _line(17, 'stroke-dasharray="10 2 2 2 2 2"');
    expect(_tooMany(line * 20000), isFalse);
    expect(_tooMany(line * 20001), isTrue);
  });

  test('empty dashes where a line ends are counted', () {
    final line = _line(10, 'stroke-dasharray="10 0 0 0 5"');
    expect(_tooMany(line * 25000), isFalse);
    expect(_tooMany(line * 25001), isTrue);
  });

  test('a curve that starts slowly is counted by the dashes it is cut into', () {
    // 60 long, but its dashes move little at first and add up to more than that.
    final dashes = '${'1 ' * 60}${'0.001 ' * 10000}1000000000 1';
    final curves = '<path d="M0 0C0 0 0 0 60 0"/>' * 20;
    expect(_tooMany('<g stroke-dasharray="$dashes">$curves</g>'), isTrue);
  });

  group('a use replaces the dashes of the shape it points at', () {
    final shape = _line(200000, 'id="a" stroke-dasharray="200000"');
    for (final (name, use) in [
      ('with its own', '<use href="#a" stroke-dasharray="1"/>'),
      ('with those it inherits', '<g stroke-dasharray="1"><use href="#a"/></g>'),
    ]) {
      test(name, () => expect(_tooMany('$shape$use'), isTrue));
    }

    test('but not those inside a group it points at', () {
      expect(_tooMany('<g id="b">$shape</g><use href="#b" stroke-dasharray="1"/>'), isFalse);
    });

    test('and one without dashes leaves them', () {
      expect(_tooMany('$shape<use href="#a"/>'), isFalse);
      expect(
        _tooMany(
          '<defs>${_line(60000, 'id="a" stroke-dasharray="1"')}</defs>${'<use href="#a"/>' * 2}',
        ),
        isTrue,
      );
    });
  });

  group('long curves are limited by the work of measuring them', () {
    test('as each dash measures the rest of its curve again', () {
      expect(_tooMany('<circle r="10000000" stroke-dasharray="1000"/>'), isTrue);
      expect(_tooMany('<path d="M0 0H60000000" stroke-dasharray="1000"/>'), isFalse);
    });

    test('even where one dash covers them', () {
      const curve = '<path d="M0 0C0 1e18 1e18 1e18 1e18 0" stroke-dasharray="1e19"/>';
      expect(_tooMany(curve), isTrue);
    });

    test('but not in a finely dashed drawing of a usual size', () {
      expect(_tooMany('<circle r="1000" stroke-dasharray="0.1"/>'), isFalse);
    });

    test('up to 20 million lines', () {
      // At most 460,000 around, each dash measuring up to 316 lines.
      expect(_tooMany('<circle r="50000" stroke-dasharray="8"/>'), isFalse);
      expect(_tooMany('<circle r="50000" stroke-dasharray="7"/>'), isTrue);
    });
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

  group('a transform reads its names as flutter_svg does', () {
    String moved(String transform) => '<g transform="$transform">${_line(4)}</g>';

    test('with any space around them', () {
      for (final space in ['', ' ', '&#10;', '&#x85;', '&#xa0;']) {
        expect(_tooMany(moved('scale$space(100000)')), isTrue);
        expect(_tooMany(moved('scale(2) ,${space}scale$space(100000)')), isTrue);
        expect(_tooMany(moved('translate$space(100000000000000000)')), isTrue);
        expect(_tooMany(moved('scale$space(2)')), isFalse);
      }
    });

    test('and refuses one it does not know', () {
      for (final transform in ['grow(2)', 'Scale(2)', 'scale', 'scale(2) 5', 'scale()']) {
        expect(_tooMany(moved(transform)), isTrue);
      }
    });

    test('unless nothing dashed is in it', () {
      expect(_tooMany('<g transform="grow(2)" stroke-dasharray="1"/>${_line(9)}'), isFalse);
    });
  });

  test('a transform on the svg itself shrinks nothing', () {
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9" transform="scale(0.1)">';
    expect(hasTooManyDashes('$svg${_line(200000)}</svg>'), isTrue);
  });

  group('a size too small to square is not rounded to nothing', () {
    final tiny = '0.${'0' * 169}3';
    for (final (name, body) in [
      ('a path', '<path transform="scale(1e176)" d="M0 0H$tiny" stroke-dasharray="1"/>'),
      (
        'scales one after another',
        '<line transform="scale(1e-200) scale(1e-130) scale(1e40)" x2="3e296" '
            'stroke-dasharray="1"/>',
      ),
      (
        'scales on nested groups',
        '<g transform="scale(1e-200)"><g transform="scale(1e-130)"><g transform="scale(1e40)">'
            '<line x2="3e296" stroke-dasharray="1"/></g></g></g>',
      ),
      (
        'a matrix',
        '<line transform="matrix(1e-170 0 0 1e-170 0 0)" x2="3e176" stroke-dasharray="1"/>',
      ),
    ]) {
      test(name, () => expect(_tooMany(body), isTrue));
    }

    test('but scale(0) still hides', () {
      expect(_tooMany('<g transform="scale(0)">${_line(900000)}</g>'), isFalse);
    });
  });

  group('elements are nested as flutter_svg nests them', () {
    final long = _line(3000000, '');
    for (final (name, body) in [
      ('past an end tag of another name', '<g stroke-dasharray="1"></x>$long'),
      ('past an end tag that opened nothing', '<g transform="scale(1000)"></x>${_line(3000)}'),
      (
        'past an end tag inside an unknown element',
        '<g stroke-dasharray="1"><a:b><c></g></a:b>$long',
      ),
      (
        'with a shape inside a shape',
        '<g stroke-dasharray="1"><path stroke-dasharray="none" d="M0 0H1">$long</path></g>',
      ),
      (
        'with a shape inside a use',
        '<g stroke-dasharray="1"><use href="#a" transform="scale(0)">$long</use></g>',
      ),
      ('after an empty symbol', '<use href="#s"/><symbol id="s" stroke-dasharray="1"/>$long'),
      ('after an empty mask', '<use href="#s"/><mask id="s" stroke-dasharray="1"/>$long'),
      ('after an empty clip path', '<g stroke-dasharray="1"><clipPath/></g>$long'),
      (
        'after an empty symbol without an id inside a symbol',
        '<use href="#s"/><symbol id="s" stroke-dasharray="1"><symbol/></symbol>$long',
      ),
    ]) {
      test(name, () => expect(_tooMany(body), isTrue));
    }

    final arrow = _line(100);
    for (final (name, body) in [
      ('with an empty mask last', '$arrow<mask id="m"/>'),
      ('with empty masks without ids between arrows', '$arrow<mask/>$arrow<mask/>$arrow'),
      ('with an empty symbol last', '$arrow<symbol id="s"/>'),
      ('with an empty clip path last', '$arrow<defs><clipPath id="a"/></defs>'),
    ]) {
      test('but shown $name', () => expect(_tooMany(body), isFalse));
    }

    test('and badly nested drawings without dashes are shown', () {
      expect(_tooMany('<g></x><text>a &amp; b</text><symbol/>${_line(3, '')}'), isFalse);
    });
  });

  group('an element used many times is read once', () {
    // Read at every use, either takes well over the limit.
    for (final (name, element) in [
      ('its transform', '<g id="a" transform="${'scale(1)' * 20000}"/>'),
      ('its outline', '<path id="a" d="M0 0${'h0' * 200000}" stroke-dasharray="1"/>'),
    ]) {
      test(name, () {
        final watch = Stopwatch()..start();
        expect(_tooMany('$element${'<use href="#a"/>' * 990}${_line(3)}'), isFalse);
        expect(watch.elapsed, lessThan(const Duration(seconds: 5)));
      });
    }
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
