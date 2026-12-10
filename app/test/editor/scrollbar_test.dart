// The page's scrollbar moves smoothly although the lazy list only lays out the lines
// near the screen, on a page whose lines differ widely in height.
import 'dart:math' as math;

import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/tiptap.dart';

// Short lines, wrapped paragraphs, headings and tall code blocks.
Map<String, Object?> _unevenPage() => doc([
  for (var i = 0; i < 120; i++) ...[
    p('Short line $i'),
    p(List.filled(i % 7 == 0 ? 90 : 4, 'word').join(' ')),
    if (i % 5 == 0) node('heading', [text('Heading $i')], {'level': 1}),
    if (i % 30 == 15) node('codeBlock', [text(List.generate(60, (n) => 'line $n').join('\n'))]),
  ],
]);

Finder get _page =>
    find.ancestor(of: find.byType(LineRow).first, matching: find.byType(Scrollable)).first;

ScrollPosition _position(WidgetTester tester) => tester.state<ScrollableState>(_page).position;

// Presses the mouse on the scrollbar thumb at the top of the page, hovering first as a
// mouse does, which shows the thumb.
Future<TestGesture> _pressThumb(WidgetTester tester, Rect page) async {
  final thumb = Offset(page.right - 4, page.top + 10);
  final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
  await gesture.addPointer(location: thumb - const Offset(40, 0));
  await gesture.moveTo(thumb);
  await tester.pumpAndSettle();
  await gesture.down(thumb);
  await tester.pump();
  return gesture;
}

void main() {
  final linux = TargetPlatformVariant.only(TargetPlatform.linux);

  testWidgets('a slow thumb drag moves the page evenly', (tester) async {
    await openPage(tester, _unevenPage());
    final position = _position(tester);
    final page = tester.getRect(_page);
    final gesture = await _pressThumb(tester, page);

    final steps = <double>[];
    for (var step = 0; step < 150; step++) {
      final before = position.pixels;
      await gesture.moveBy(const Offset(0, 2));
      await tester.pump();
      steps.add(position.pixels - before);
    }
    await gesture.up();
    await tester.pumpAndSettle();

    // Each 2 px of thumb moves the page the same amount; before, one moved it 4,600 px.
    expect(steps.reduce(math.min), greaterThan(0));
    expect(steps.reduce(math.max) - steps.reduce(math.min), lessThan(1));
  }, variant: linux);

  testWidgets('dragging the thumb to the bottom reaches the end of the page', (tester) async {
    await openPage(tester, _unevenPage());
    final position = _position(tester);
    final page = tester.getRect(_page);
    final gesture = await _pressThumb(tester, page);

    for (var y = page.top + 10; y < page.bottom; y += 20) {
      await gesture.moveBy(const Offset(0, 20));
      await tester.pump();
    }
    await gesture.up();
    await tester.pumpAndSettle();

    expect(position.extentAfter, 0);
    expect(find.textContaining('Short line 119'), findsOneWidget);
  }, variant: linux);

  testWidgets('wheel scrolling keeps the page height steady', (tester) async {
    await openPage(tester, _unevenPage());
    final position = _position(tester);
    final page = tester.getRect(_page);

    final heights = <double>[];
    while (position.extentAfter > 0) {
      await tester.sendEventToBinding(
        PointerScrollEvent(position: page.center, scrollDelta: const Offset(0, 300)),
      );
      await tester.pump();
      heights.add(position.maxScrollExtent);
    }

    // Flutter's own guess swung from 12,000 to 29,000 px on this page.
    expect(heights.reduce(math.max) / heights.reduce(math.min), lessThan(1.25));
  }, variant: linux);
}
