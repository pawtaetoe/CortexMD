// Lines a toggle or heading fold shows fade in once at their full height, and the lines below
// slide down; lines built later by scrolling, or as the page opens, just show; hidden lines go
// at once.
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/math_view.dart';
import 'package:cortexmd/src/ui/kit/flip.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/tiptap.dart';

// A closed toggle over `count` body lines.
Map<String, Object?> _toggle(int count) => doc([
  {
    'type': 'details',
    'content': [
      {
        'type': 'detailsSummary',
        'content': [text('Summary')],
      },
      {
        'type': 'detailsContent',
        'content': [for (var i = 0; i < count; i++) p('body $i')],
      },
    ],
  },
]);

double _opacityOf(WidgetTester tester, String line) => tester
    .widget<Opacity>(find.ancestor(of: find.text(line), matching: find.byType(Opacity)).first)
    .opacity;

double _heightOf(WidgetTester tester, String line) =>
    tester.getSize(find.ancestor(of: find.text(line), matching: find.byType(LineRow))).height;

Finder _flipOf(String line) => find.ancestor(of: find.text(line), matching: find.byType(FlipSlide));

void main() {
  testWidgets('lines a toggle opens fade in at their full height', (tester) async {
    await openPage(tester, _toggle(3));

    await tester.tap(find.bySemanticsLabel('Open toggle'));
    await tester.pump();

    expect(_opacityOf(tester, 'body 0'), 0);
    final first = _heightOf(tester, 'body 0');
    expect(first, greaterThan(Font.body));

    await tester.pump(const Duration(milliseconds: 60));

    expect(_opacityOf(tester, 'body 0'), inExclusiveRange(0, 1));

    await tester.pumpAndSettle();

    expect(_opacityOf(tester, 'body 0'), 1);
    expect(_heightOf(tester, 'body 0'), first);
  });

  testWidgets('the line below an opened toggle slides down from where it was', (tester) async {
    final toggle = _toggle(3);
    (toggle['content']! as List).add(p('after'));
    await openPage(tester, toggle);
    final was = tester.getTopLeft(find.text('after')).dy;

    await tester.tap(find.bySemanticsLabel('Open toggle'));
    await tester.pump();

    // The first frame shows it where it was, though its place is lower now.
    expect(tester.getTopLeft(find.text('after')).dy, closeTo(was, 0.5));

    await tester.pump(const Duration(milliseconds: 60));
    final sliding = tester.getTopLeft(find.text('after')).dy;
    expect(sliding, greaterThan(was + 1));

    await tester.pumpAndSettle();
    final settled = tester.getTopLeft(find.text('after')).dy;
    expect(settled, greaterThan(sliding));
    expect(settled - was, closeTo(3 * _heightOf(tester, 'body 0'), 1));
  });

  testWidgets('under reduced motion the line below an opened toggle jumps', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
      disableAnimations: true,
    );
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final toggle = _toggle(3);
    (toggle['content']! as List).add(p('after'));
    await openPage(tester, toggle);
    final was = tester.getTopLeft(find.text('after')).dy;

    await tester.tap(find.bySemanticsLabel('Open toggle'));
    await tester.pump();

    expect(
      tester.getTopLeft(find.text('after')).dy - was,
      closeTo(3 * _heightOf(tester, 'body 0'), 1),
    );
  });

  testWidgets('closing a toggle hides its lines at once', (tester) async {
    await openPage(tester, _toggle(3));
    await tester.tap(find.bySemanticsLabel('Open toggle'));
    await tester.pumpAndSettle();

    await tester.tap(find.bySemanticsLabel('Close toggle'));
    await tester.pump();

    expect(find.text('body 0'), findsNothing);
  });

  testWidgets('lines a heading unfold shows fade in', (tester) async {
    final (editor, _) = await openPage(
      tester,
      doc([
        node('heading', [text('Section')], {'level': 2}),
        p('inside'),
      ]),
    );
    editor.toggleFold(editor.idAt(0));
    await tester.pumpAndSettle();
    expect(find.text('inside'), findsNothing);

    editor.toggleFold(editor.idAt(0));
    await tester.pump();

    expect(_opacityOf(tester, 'inside'), 0);

    await tester.pumpAndSettle();

    expect(_opacityOf(tester, 'inside'), 1);
  });

  testWidgets('lines shown as the page opens, or scrolled to later, do not fade', (tester) async {
    await openPage(tester, _toggle(120));

    expect(
      find.descendant(of: find.byType(LineRow), matching: find.byType(FlipSlide)),
      findsNothing,
    );

    await tester.tap(find.bySemanticsLabel('Open toggle'));
    await tester.pumpAndSettle();
    // Far below the screen, so its row is built only by scrolling to it.
    expect(find.text('body 119', skipOffstage: false), findsNothing);

    await tester.scrollUntilVisible(
      find.text('body 119'),
      300,
      scrollable: find
          .ancestor(of: find.byType(LineRow).first, matching: find.byType(Scrollable))
          .first,
    );

    expect(_flipOf('body 119'), findsNothing);
  });

  testWidgets('a formula’s Details slide the line below down as they open', (tester) async {
    await openPage(
      tester,
      doc([
        {
          'type': 'blockMath',
          'attrs': {'latex': r'x^2'},
        },
        p('after'),
      ]),
    );
    // The equation's button; the painted math takes no hits itself.
    await tester.tap(
      find.ancestor(of: find.byType(MathPaint), matching: find.byType(Pressable)).first,
    );
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, r'\frac{a');
    await tester.pumpAndSettle();
    final was = tester.getTopLeft(find.text('after')).dy;

    await tester.tap(find.text('Details'));
    await tester.pump();

    expect(tester.getTopLeft(find.text('after')).dy, closeTo(was, 0.5));

    await tester.pumpAndSettle();
    final grew = tester.getSize(find.text('Unmatched brace.')).height;
    expect(tester.getTopLeft(find.text('after')).dy - was, closeTo(grew, 1));
  });

  testWidgets('under reduced motion revealed lines fade in at their full height', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
      disableAnimations: true,
    );
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await openPage(tester, _toggle(3));

    await tester.tap(find.bySemanticsLabel('Open toggle'));
    await tester.pump();

    expect(_opacityOf(tester, 'body 0'), 0);
    final first = _heightOf(tester, 'body 0');

    await tester.pumpAndSettle();

    expect(_heightOf(tester, 'body 0'), first);
    expect(_opacityOf(tester, 'body 0'), 1);
  });
}
