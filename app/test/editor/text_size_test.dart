// The editor at a page's text size (Small 15, Medium 16, Large 18 px): the block handle
// stays centred on its line, and math grows and shrinks with the text.
import 'package:cortexmd/src/editor/widgets/block_handle.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/math_view.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart' show Font;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

Future<void> _choose(WidgetTester tester, TextSize size) async {
  shellWorkspace(tester).pageFonts.chooseSize(editorPage, size);
  await tester.pumpAndSettle();
}

// The drawn width of the page's only `MathPaint`, the line's own scaling included.
double _mathWidth(WidgetTester tester) => tester.getRect(find.byType(MathPaint)).width;

void main() {
  for (final size in TextSize.values) {
    testWidgets('at ${size.name} text the handle centres on a one-line paragraph', (tester) async {
      await openPage(tester, doc([p('First'), p('Second')]));
      await _choose(tester, size);

      final line = find.byWidgetPredicate(
        (widget) => widget is EditableText && widget.controller.text == 'Second',
      );
      final row = find.ancestor(of: line, matching: find.byType(LineRow));
      final handle = find.descendant(
        of: find.descendant(of: row, matching: find.byType(BlockHandle)),
        matching: find.byWidgetPredicate(
          (widget) => widget is SizedBox && widget.width == handleGutter,
        ),
      );

      expect(tester.getSize(line).height, closeTo(size.pixels * Font.bodyHeight, 0.5));
      // The text engine's line metrics land within a quarter pixel of the nominal height.
      expect(tester.getCenter(handle).dy, closeTo(tester.getCenter(line).dy, 0.25));
    });
  }

  testWidgets('block math follows the page\'s text size', (tester) async {
    await openPage(
      tester,
      doc([
        {
          'type': 'blockMath',
          'attrs': {'latex': 'x^2'},
        },
      ]),
    );
    final medium = _mathWidth(tester);

    await _choose(tester, TextSize.large);
    expect(_mathWidth(tester), closeTo(medium * 18 / 16, 0.01));
    await _choose(tester, TextSize.small);
    expect(_mathWidth(tester), closeTo(medium * 15 / 16, 0.01));
  });

  testWidgets('inline math follows the page\'s text size', (tester) async {
    await openPage(
      tester,
      doc([
        node('paragraph', [
          text('a '),
          {
            'type': 'inlineMath',
            'attrs': {'latex': 'y'},
          },
        ]),
      ]),
    );
    final medium = _mathWidth(tester);

    await _choose(tester, TextSize.large);
    expect(_mathWidth(tester), closeTo(medium * 18 / 16, 0.01));
  });

  testWidgets('inline math that doesn\'t parse is scaled once, as the line\'s text is', (
    tester,
  ) async {
    await openPage(
      tester,
      doc([
        node('paragraph', [
          text('a '),
          {
            'type': 'inlineMath',
            'attrs': {'latex': r'\frac{a'},
          },
        ]),
      ]),
    );
    final source = find.text(r'\frac{a');
    final medium = tester.getRect(source).height;

    await _choose(tester, TextSize.large);
    expect(tester.getRect(source).height, closeTo(medium * 18 / 16, 0.5));
  });

  testWidgets('a page link is scaled once, as the line\'s text is', (tester) async {
    await openPage(
      tester,
      doc([
        node('paragraph', [
          text('See '),
          {
            'type': 'wikilink',
            'attrs': {'target': 'Reading list', 'alias': null},
          },
        ]),
      ]),
    );
    final chip = find.descendant(of: find.byType(LineRow), matching: find.text('Reading list'));
    final medium = tester.getRect(chip).width;

    await _choose(tester, TextSize.large);
    expect(tester.getRect(chip).width, closeTo(medium * 18 / 16, 0.5));
  });
}
