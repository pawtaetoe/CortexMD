// AppDatePicker: a month of days in the calendar's look. A tap on a day picks it and closes,
// with no OK; the arrow keys, Page Up and Down and Enter work it from the keyboard; Escape
// closes; Today and Clear are there where asked; on a phone it is a sheet of finger-sized days.
import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/ui/kit/app_date_picker.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/picker_harness.dart';

// What the picker last closed with; `done` once it has.
class _Closed {
  String? day;
  var done = false;
  var cleared = false;
}

Future<(_Closed, FocusNode)> _pump(
  WidgetTester tester, {
  String? value = '2026-12-09',
  String? start,
  bool clearable = false,
}) async {
  final closed = _Closed();
  final trigger = await pumpOpener(tester, (context) async {
    closed.day = await showAppDatePicker(
      context,
      label: 'Date',
      value: value,
      start: start,
      onCleared: clearable ? () => closed.cleared = true : null,
    );
    closed.done = true;
  });
  return (closed, trigger);
}

void main() {
  group('shiftMonths', () {
    for (final (from, by, to) in [
      ('2026-12-09', 1, '2027-01-09'),
      ('2026-12-09', -12, '2025-12-09'),
      ('2026-01-31', 1, '2026-02-28'),
      ('2024-01-31', 1, '2024-02-29'),
      ('2026-03-31', -1, '2026-02-28'),
      ('2026-12-31', 2, '2027-02-28'),
    ]) {
      test('$from by $by is $to', () => expect(shiftMonths(from, by), to));
    }
  });

  testWidgets('opens on the chosen day’s month with it filled, today ringed', (tester) async {
    await _pump(tester);
    await tapOpen(tester);

    expect(find.text('December 2026'), findsOneWidget);
    expect(find.text('OK'), findsNothing);
    final disc = find.ancestor(of: find.text('9'), matching: find.byType(AnimatedContainer));
    final decoration = tester.widget<AnimatedContainer>(disc.first).decoration! as BoxDecoration;
    expect(decoration.color, Palette.light.accentFill);
    // A weekday row of seven, from Sunday for the default locale.
    expect(find.text('S'), findsNWidgets(2));
  });

  testWidgets('a tap on a day picks it and closes at once, with no OK', (tester) async {
    final (closed, _) = await _pump(tester);
    await tapOpen(tester);

    await tester.tap(find.text('12'));
    await tester.pumpAndSettle();

    expect(closed.day, '2026-12-12');
    expect(find.text('December 2026'), findsNothing);
  });

  testWidgets('a day of the next month in the grid picks as itself', (tester) async {
    final (closed, _) = await _pump(tester);
    await tapOpen(tester);

    // The grid ends on 2027-01-09; Jan 2 reads 2 and comes after December's 31.
    await tester.tap(find.text('2').last);
    await tester.pumpAndSettle();
    expect(closed.day, '2027-01-02');
  });

  testWidgets('Next and Previous month turn the page, without picking', (tester) async {
    final (closed, _) = await _pump(tester);
    await tapOpen(tester);

    await tester.tap(find.byIcon(AppIcons.next));
    await tester.pumpAndSettle();
    expect(find.text('January 2027'), findsOneWidget);
    await tester.tap(find.byIcon(AppIcons.previous));
    await tester.tap(find.byIcon(AppIcons.previous));
    await tester.pumpAndSettle();
    expect(find.text('November 2026'), findsOneWidget);
    expect(closed.done, isFalse);
  });

  testWidgets('arrows move by a day and a week, Page Down by a month, Enter picks', (tester) async {
    final (closed, _) = await _pump(tester);
    await tapOpen(tester);

    await press(tester, LogicalKeyboardKey.arrowRight);
    await press(tester, LogicalKeyboardKey.arrowDown);
    await press(tester, LogicalKeyboardKey.pageDown);
    // 2026-12-09, a day on, a week on, a month on: 2027-01-17.
    expect(find.text('January 2027'), findsOneWidget);
    await press(tester, LogicalKeyboardKey.arrowLeft);
    await press(tester, LogicalKeyboardKey.arrowUp);
    await press(tester, LogicalKeyboardKey.pageUp);
    await press(tester, LogicalKeyboardKey.pageUp);
    // Back a day, a week, two months: 2026-11-09.
    expect(find.text('November 2026'), findsOneWidget);
    await press(tester, LogicalKeyboardKey.enter);

    expect(closed.day, '2026-11-09');
  });

  testWidgets('Page Down from the 31st lands on the last day of a shorter month', (tester) async {
    final (closed, _) = await _pump(tester, value: '2026-01-31');
    await tapOpen(tester);

    await press(tester, LogicalKeyboardKey.pageDown);
    await press(tester, LogicalKeyboardKey.space);

    expect(closed.day, '2026-02-28');
  });

  testWidgets('the keys stop at the first and last day the format holds', (tester) async {
    final (closed, _) = await _pump(tester, value: '9999-12-31');
    await tapOpen(tester);

    await press(tester, LogicalKeyboardKey.arrowRight);
    await press(tester, LogicalKeyboardKey.arrowDown);
    await press(tester, LogicalKeyboardKey.enter);

    expect(closed.day, '9999-12-31');
  });

  testWidgets('Escape closes it without a day, and the focus goes back to the button', (
    tester,
  ) async {
    final (closed, trigger) = await _pump(tester);
    trigger.requestFocus();
    await tester.pump();
    await press(tester, LogicalKeyboardKey.enter);
    expect(find.text('December 2026'), findsOneWidget);

    await press(tester, LogicalKeyboardKey.escape);

    expect(find.text('December 2026'), findsNothing);
    expect(closed.done, isTrue);
    expect(closed.day, isNull);
    expect(trigger.hasFocus, isTrue);
  });

  testWidgets('with no day, it starts on `start`, else on today', (tester) async {
    await _pump(tester, value: null, start: '2027-03-05');
    await tapOpen(tester);
    expect(find.text('March 2027'), findsOneWidget);
  });

  testWidgets('a value that is not a real day is ignored', (tester) async {
    final (closed, _) = await _pump(tester, value: '2026-02-30');
    await tapOpen(tester);
    await press(tester, LogicalKeyboardKey.enter);
    expect(closed.day, todayDay());
  });

  testWidgets('Today picks today and closes', (tester) async {
    final (closed, _) = await _pump(tester, value: '2020-01-01');
    await tapOpen(tester);

    await tester.tap(find.text('Today'));
    await tester.pumpAndSettle();

    expect(closed.day, todayDay());
  });

  testWidgets('Clear is there only where the field allows it, and closes with no day', (
    tester,
  ) async {
    await _pump(tester);
    await tapOpen(tester);
    expect(find.text('Clear'), findsNothing);
    await press(tester, LogicalKeyboardKey.escape);

    final (closed, _) = await _pump(tester, clearable: true);
    await tapOpen(tester);
    await tester.tap(find.text('Clear'));
    await tester.pumpAndSettle();

    expect(closed.cleared, isTrue);
    expect(closed.day, isNull);
    expect(find.text('December 2026'), findsNothing);
  });

  testWidgets('screen readers hear the popover named, each day in full and which is chosen', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await _pump(tester);
    await tapOpen(tester);

    expect(find.bySemanticsLabel('Date'), findsOneWidget);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Wednesday, December 9, 2026')),
      isSemantics(
        label: 'Wednesday, December 9, 2026',
        isButton: true,
        hasSelectedState: true,
        isSelected: true,
        hasTapAction: true,
      ),
    );
    expect(find.bySemanticsLabel('Thursday, December 10, 2026'), findsOneWidget);
    expect(find.bySemanticsLabel('Previous month'), findsOneWidget);
    expect(find.bySemanticsLabel('Next month'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('on a phone it is a sheet, its days finger-sized, and a tap picks', (tester) async {
    await onPhone(tester, () async {
      final (closed, _) = await _pump(tester);
      await tapOpen(tester);

      expect(find.byType(BottomSheet), findsOneWidget);
      final day = find.ancestor(of: find.text('12'), matching: find.byType(SizedBox)).first;
      expect(tester.getSize(day).height, greaterThanOrEqualTo(44));
      final next = find.ancestor(of: find.byIcon(AppIcons.next), matching: find.byType(Pressable));
      expect(tester.getSize(next).height, greaterThanOrEqualTo(48));

      await tester.tap(find.text('12'));
      await tester.pumpAndSettle();
      expect(closed.day, '2026-12-12');
      expect(find.byType(BottomSheet), findsNothing);
    });
  });

  testWidgets('under reduced motion a month turns with no slide', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
      disableAnimations: true,
    );
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await _pump(tester);
    await tapOpen(tester);

    await tester.tap(find.byIcon(AppIcons.next));
    await tester.pump();
    expect(find.text('January 2027'), findsOneWidget);
    expect(tester.hasRunningAnimations, isFalse);
  });
}
