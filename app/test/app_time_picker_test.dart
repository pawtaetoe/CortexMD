// AppTimePicker: a field to type a time in, over a list of times every half hour. A tap on a
// time picks it and closes, with no OK; Up, Down and Enter work it from the keyboard; Escape
// closes; on a phone it is a sheet of finger-sized rows that leaves the keyboard shut.
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/app_time_picker.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/picker_harness.dart';

class _Closed {
  String? time;
  var done = false;
  var cleared = false;
}

Future<(_Closed, FocusNode)> _pump(
  WidgetTester tester, {
  String? value = '09:30',
  bool clearable = false,
}) async {
  final closed = _Closed();
  final trigger = await pumpOpener(tester, (context) async {
    closed.time = await showAppTimePicker(
      context,
      label: 'Time',
      value: value,
      onCleared: clearable ? () => closed.cleared = true : null,
    );
    closed.done = true;
  });
  return (closed, trigger);
}

void main() {
  group('parseTypedTime', () {
    for (final (text, time) in [
      ('9', '09:00'),
      ('09', '09:00'),
      ('14', '14:00'),
      ('9:30', '09:30'),
      ('930', '09:30'),
      ('0930', '09:30'),
      ('1430', '14:30'),
      ('14:05', '14:05'),
      ('9.30', '09:30'),
      ('9h30', '09:30'),
      ('9am', '09:00'),
      ('9 AM', '09:00'),
      ('9:30 pm', '21:30'),
      ('2:30pm', '14:30'),
      ('12am', '00:00'),
      ('12 a', '00:00'),
      ('12pm', '12:00'),
      ('12:15 p', '12:15'),
      ('0', '00:00'),
      ('23:59', '23:59'),
    ]) {
      test('"$text" is $time', () => expect(parseTypedTime(text), time));
    }

    for (final text in [
      '',
      ' ',
      'noon',
      '24',
      '24:00',
      '9:60',
      '960',
      '13pm',
      '0am',
      '9:3',
      '1:2:3',
    ]) {
      test('"$text" is no time', () => expect(parseTypedTime(text), isNull));
    }
  });

  testWidgets('opens with the half hours listed, the chosen one ticked and in view', (
    tester,
  ) async {
    await _pump(tester);
    await tapOpen(tester);

    expect(find.text('9:30 AM'), findsOneWidget);
    expect(find.byIcon(AppIcons.chosen), findsOneWidget);
    expect(find.text('Type a time, like 9:30'), findsOneWidget);
    expect(find.text('OK'), findsNothing);
    // Scrolled to it, not left at midnight.
    expect(find.text('12:00 AM'), findsNothing);
  });

  testWidgets('on a computer the field has the focus from the start, so typing needs no click', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    try {
      final (closed, _) = await _pump(tester);
      await tapOpen(tester);
      expect(tester.widget<EditableText>(find.byType(EditableText)).focusNode.hasFocus, isTrue);

      await tester.enterText(find.byType(TextField), '815');
      await press(tester, LogicalKeyboardKey.enter);
      expect(closed.time, '08:15');
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('a tap on a time picks it and closes at once, with no OK', (tester) async {
    final (closed, _) = await _pump(tester);
    await tapOpen(tester);

    await tester.tap(find.text('10:30 AM'));
    await tester.pumpAndSettle();

    expect(closed.time, '10:30');
    expect(find.text('Type a time, like 9:30'), findsNothing);
  });

  testWidgets('typing a time and Enter picks it, off the half hours too', (tester) async {
    final (closed, _) = await _pump(tester);
    await tapOpen(tester);

    await tester.enterText(find.byType(TextField), '2:45 pm');
    await tester.pumpAndSettle();
    // Listed where it falls, and ready for Enter.
    expect(find.text('2:45 PM'), findsOneWidget);
    await press(tester, LogicalKeyboardKey.enter);

    expect(closed.time, '14:45');
  });

  testWidgets('a time that is not one says how to type it, and Enter picks nothing', (
    tester,
  ) async {
    final (closed, _) = await _pump(tester);
    await tapOpen(tester);

    await tester.enterText(find.byType(TextField), '25:99');
    await tester.pumpAndSettle();
    expect(find.text('Try 9:30, 930 or 2:30 pm.'), findsOneWidget);
    await press(tester, LogicalKeyboardKey.enter);
    expect(closed.done, isFalse);

    await tester.enterText(find.byType(TextField), '10');
    await tester.pumpAndSettle();
    expect(find.text('Try 9:30, 930 or 2:30 pm.'), findsNothing);
    await press(tester, LogicalKeyboardKey.enter);
    expect(closed.time, '10:00');
  });

  testWidgets('Down and Up move through the list and Enter picks, with the field in focus', (
    tester,
  ) async {
    final (closed, _) = await _pump(tester);
    await tapOpen(tester);

    await press(tester, LogicalKeyboardKey.arrowDown);
    await press(tester, LogicalKeyboardKey.arrowDown);
    await press(tester, LogicalKeyboardKey.arrowUp);
    // 9:30, two on, one back: 10:00.
    await press(tester, LogicalKeyboardKey.enter);

    expect(closed.time, '10:00');
  });

  testWidgets('Enter alone keeps the time it opened on', (tester) async {
    final (closed, _) = await _pump(tester);
    await tapOpen(tester);
    await press(tester, LogicalKeyboardKey.enter);
    expect(closed.time, '09:30');
  });

  testWidgets('with no time, it starts on 9:00', (tester) async {
    final (closed, _) = await _pump(tester, value: null);
    await tapOpen(tester);
    expect(find.byIcon(AppIcons.chosen), findsNothing);
    await press(tester, LogicalKeyboardKey.enter);
    expect(closed.time, '09:00');
  });

  testWidgets('a time between the half hours is listed in its place, ticked', (tester) async {
    await _pump(tester, value: '09:45');
    await tapOpen(tester);

    expect(find.text('9:45 AM'), findsOneWidget);
    expect(find.byIcon(AppIcons.chosen), findsOneWidget);
    expect(
      tester.getTopLeft(find.text('9:30 AM')).dy,
      lessThan(tester.getTopLeft(find.text('9:45 AM')).dy),
    );
    expect(
      tester.getTopLeft(find.text('9:45 AM')).dy,
      lessThan(tester.getTopLeft(find.text('10:00 AM')).dy),
    );
  });

  testWidgets('Escape closes it without a time, and the focus goes back to the button', (
    tester,
  ) async {
    final (closed, trigger) = await _pump(tester);
    trigger.requestFocus();
    await tester.pump();
    await press(tester, LogicalKeyboardKey.enter);
    expect(find.byType(TextField), findsOneWidget);

    await press(tester, LogicalKeyboardKey.escape);

    expect(find.byType(TextField), findsNothing);
    expect(closed.done, isTrue);
    expect(closed.time, isNull);
    expect(trigger.hasFocus, isTrue);
  });

  testWidgets('Clear is there only where the field allows it, and closes with no time', (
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
    expect(closed.time, isNull);
    expect(find.byType(TextField), findsNothing);
  });

  testWidgets('screen readers hear the popover named, the field labelled and each time', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await _pump(tester);
    await tapOpen(tester);

    expect(find.bySemanticsLabel('Time'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('Type a time')), findsWidgets);
    expect(
      tester.getSemantics(find.bySemanticsLabel('9:30 AM')),
      isSemantics(
        label: '9:30 AM',
        isButton: true,
        hasSelectedState: true,
        isSelected: true,
        hasTapAction: true,
      ),
    );
    expect(find.bySemanticsLabel('10:00 AM'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('on a phone it is a sheet of finger-sized rows, the keyboard left shut', (
    tester,
  ) async {
    await onPhone(tester, () async {
      final (closed, _) = await _pump(tester);
      await tapOpen(tester);

      expect(find.byType(BottomSheet), findsOneWidget);
      final field = tester.widget<EditableText>(find.byType(EditableText));
      expect(field.focusNode.hasFocus, isFalse);
      final row = find.ancestor(
        of: find.text('10:00 AM'),
        matching: find.byType(AnimatedContainer),
      );
      expect(tester.getSize(row.first).height, greaterThanOrEqualTo(48));

      await tester.tap(find.text('10:00 AM'));
      await tester.pumpAndSettle();
      expect(closed.time, '10:00');
      expect(find.byType(BottomSheet), findsNothing);
    });
  });
}
