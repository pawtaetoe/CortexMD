// The history sheet and the compare sheet slide 12 px and fade in over Motion.view, and take
// their place at once when the platform asks for less motion.
import 'package:cortexmd/src/ui/history/history_sheet.dart';
import 'package:cortexmd/src/ui/kit/motion.dart';
import 'package:cortexmd/src/ui/page/conflict_compare.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _copy = 'Journal.conflict-1.md';
const _half = Duration(milliseconds: 75);

void _reduceMotion(WidgetTester tester) {
  tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
    disableAnimations: true,
  );
  addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
}

Finder _row(String title) => find.descendant(of: find.byType(RowBody), matching: find.text(title));

// The history sheet, opened over Journal.
Future<void> _openHistory(WidgetTester tester) async {
  await pumpShell(tester);
  await tester.tap(_row('Journal'));
  await tester.pumpAndSettle();
  shellWorkspace(tester).history.value = 'Journal.md';
  await tester.pump();
}

double _historyOpacity(WidgetTester tester) => tester
    .widget<Opacity>(find.ancestor(of: find.byType(HistorySheet), matching: find.byType(Opacity)))
    .opacity;

double _historyShift(WidgetTester tester) => tester
    .widget<Transform>(
      find.ancestor(of: find.byType(HistorySheet), matching: find.byType(Transform)).first,
    )
    .transform
    .getTranslation()
    .x;

// The compare sheet, opened over a conflict copy of Journal.
Future<void> _openCompare(WidgetTester tester) async {
  final backend = FakeBackend();
  backend.pages['local']![_copy] = 'Journal (conflict copy)';
  backend.conflicts[_copy] = 'Journal.md';
  await pumpShell(tester, backend: backend);
  await tester.tap(_row('Journal (conflict copy)'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Compare'));
  // One frame to push the route, one for its animation to start from.
  await tester.pump();
  await tester.pump();
}

double _compareOpacity(WidgetTester tester) => tester
    .widget<FadeTransition>(
      find.ancestor(of: find.byType(ConflictCompare), matching: find.byType(FadeTransition)).first,
    )
    .opacity
    .value;

void main() {
  group('the history sheet', () {
    testWidgets('slides in and fades over Motion.view', (tester) async {
      await _openHistory(tester);
      expect(_historyOpacity(tester), 0);
      expect(_historyShift(tester), 12);

      await tester.pump(_half);
      expect(_historyOpacity(tester), allOf(greaterThan(0), lessThan(1)));
      expect(_historyShift(tester), allOf(greaterThan(0), lessThan(12)));

      await tester.pump(Motion.view);
      expect(_historyOpacity(tester), 1);
      expect(_historyShift(tester), 0);
    });

    testWidgets('is there at once under reduced motion', (tester) async {
      _reduceMotion(tester);
      await _openHistory(tester);
      expect(_historyOpacity(tester), 1);
      expect(_historyShift(tester), 0);
    });

    testWidgets('fades out before it goes', (tester) async {
      await _openHistory(tester);
      await tester.pumpAndSettle();
      shellWorkspace(tester).history.value = null;
      await tester.pump();
      await tester.pump(_half);
      expect(find.byType(HistorySheet), findsOneWidget);
      await tester.pumpAndSettle();
      expect(find.byType(HistorySheet), findsNothing);
    });

    testWidgets('closes in one frame under reduced motion', (tester) async {
      _reduceMotion(tester);
      await _openHistory(tester);
      shellWorkspace(tester).history.value = null;
      await tester.pump();
      expect(find.byType(HistorySheet), findsNothing);
    });
  });

  group('the compare sheet', () {
    testWidgets('fades in over Motion.view', (tester) async {
      await _openCompare(tester);
      await tester.pump(_half);
      expect(_compareOpacity(tester), allOf(greaterThan(0), lessThan(1)));

      await tester.pump(Motion.view);
      expect(_compareOpacity(tester), 1);
    });

    testWidgets('is there at once under reduced motion', (tester) async {
      _reduceMotion(tester);
      await _openCompare(tester);
      await tester.pump(const Duration(milliseconds: 1));
      expect(_compareOpacity(tester), 1);
    });
  });
}
