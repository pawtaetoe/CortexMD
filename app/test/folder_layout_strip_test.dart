// The folder view's layout strip keeps a finger's target at any width and text size: it scrolls
// where it is wider than the room, with the chosen layout in view, and stays whole on a desktop.
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/ui/kit/choice_strip.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

final _strip = find.byType(ChoiceStrip<PageMode>);
final _viewport = find.descendant(of: _strip, matching: find.byType(SingleChildScrollView));

// Opens Projects in `mode` at `size` and `scale` times the text size, and returns every layout
// error reported while it did.
Future<List<String>> _open(WidgetTester tester, Size size, double scale, PageMode mode) async {
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  final reports = <String>[];
  final handler = FlutterError.onError;
  FlutterError.onError = (details) => reports.add(details.toString());
  addTearDown(() => FlutterError.onError = handler);
  await pumpShell(tester, backend: FakeBackend(), size: size);
  // The test font wraps the search hint, which can leave the row below the fold.
  await tester.scrollUntilVisible(
    find.text('Projects'),
    100,
    scrollable: find.descendant(
      of: find.byType(CustomScrollView),
      matching: find.byType(Scrollable),
    ),
  );
  await tester.tap(find.text('Projects'));
  await tester.pumpAndSettle();
  shellWorkspace(tester).views.set('Projects.md', mode);
  await tester.pumpAndSettle();
  FlutterError.onError = handler;
  return reports;
}

ScrollPosition _position(WidgetTester tester) => tester
    .state<ScrollableState>(find.descendant(of: _viewport, matching: find.byType(Scrollable)))
    .position;

void main() {
  group('on a 360 px phone at twice the text size', () {
    testWidgets('every choice is at least 48 px and nothing overflows', (tester) async {
      final reports = await _open(tester, const Size(360, 800), 2, PageMode.table);
      expect(reports, isEmpty);
      final choices = find.descendant(of: _strip, matching: find.byType(Pressable));
      expect(choices, findsNWidgets(PageMode.values.length));
      for (final choice in choices.evaluate()) {
        final size = tester.getSize(find.byWidget(choice.widget));
        expect(size.width, greaterThanOrEqualTo(48));
        expect(size.height, greaterThanOrEqualTo(48));
      }
    });

    testWidgets('the strip scrolls within the room it has', (tester) async {
      await _open(tester, const Size(360, 800), 2, PageMode.table);
      expect(_position(tester).maxScrollExtent, greaterThan(0));
      expect(tester.getSize(_viewport).width, lessThanOrEqualTo(360));
    });

    testWidgets('the chosen layout is brought into view', (tester) async {
      await _open(tester, const Size(360, 800), 2, PageMode.calendar);
      final view = tester.getRect(_viewport);
      final item = tester.getRect(
        find.descendant(of: _strip, matching: find.widgetWithText(Pressable, 'Calendar')),
      );
      expect(item.left, greaterThanOrEqualTo(view.left));
      expect(item.right, lessThanOrEqualTo(view.right));
      expect(_position(tester).pixels, greaterThan(0));
    });
  });

  testWidgets('on a wide window the strip takes its own width and does not scroll', (tester) async {
    final reports = await _open(tester, const Size(1440, 900), 1, PageMode.table);
    expect(reports, isEmpty);
    expect(_position(tester).maxScrollExtent, 0);
  });
}
