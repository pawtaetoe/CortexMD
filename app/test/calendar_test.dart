// The Calendar: its day maths, moving and ticking through CalendarState, and the view's
// Month, Week and Agenda, new events, drags and render scope.
import 'dart:ui' show Tristate;

import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/views.dart';
import 'package:cortexmd/src/state/calendar_state.dart';
import 'package:cortexmd/src/ui/calendar/calendar_view.dart';
import 'package:cortexmd/src/ui/calendar/day_cell.dart';
import 'package:cortexmd/src/ui/calendar/new_event_dialog.dart';
import 'package:cortexmd/src/ui/calendar/week_columns.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/kit/selector.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

CalendarEvent _event(String path, String date, {String? end, String? time}) => CalendarEvent(
  path: path,
  title: path.replaceFirst('.md', ''),
  date: date,
  end: end ?? date,
  time: time,
);

// A FakeBackend with Journal dated today and Reading list two days on, for two days.
FakeBackend _dated() {
  final today = todayDay();
  return FakeBackend()
    ..properties['Journal.md'] = {'date': today, 'time': '09:30'}
    ..properties['Reading list.md'] = {'date': addDays(today, 2), 'end': addDays(today, 3)};
}

// A FakeBackend whose next `failReads` calendar reads fail, as an index out of reach would.
class _UnreadableCalendar extends FakeBackend {
  var failReads = 0;

  @override
  Future<CalendarRange> calendar(String from, String to, String today) async {
    if (failReads > 0) {
      failReads--;
      calendarReads.add((from, to));
      throw const BridgeError(code: 'INTERNAL', message: 'The index is busy.');
    }
    return super.calendar(from, to, today);
  }
}

// The subtree drawing `mode`, keyed by the mode and the calendars shown.
Finder _modeView(CalendarMode mode) => find.byWidgetPredicate((widget) {
  final key = widget.key;
  return key is ValueKey<(CalendarMode, int)> && key.value.$1 == mode;
});

Future<void> _openCalendar(WidgetTester tester) async {
  await tester.tap(find.text('Calendar'));
  await tester.pumpAndSettle();
}

// Types `time` into the open time picker and keeps it.
Future<void> _pickTime(WidgetTester tester, String time) async {
  await tester.enterText(find.widgetWithText(TextField, 'Type a time, like 9:30'), time);
  await tester.testTextInput.receiveAction(TextInputAction.done);
  await tester.pumpAndSettle();
}

void main() {
  group('calendar dates', () {
    test('a month grid starts on the week holding the 1st and shows six weeks', () {
      final days = monthDays('2026-12-17', 1);
      expect(days, hasLength(monthGridDays));
      expect(days.first, '2026-11-30');
      expect(days.last, '2027-01-10');
      expect(monthDays('2026-12-17', 0).first, '2026-11-29');
    });

    test('steps cross months and years, and only real days and times read', () {
      expect(stepped(CalendarMode.month, '2026-12-31', 1), '2027-01-01');
      expect(stepped(CalendarMode.week, '2026-12-29', 1), '2027-01-05');
      expect(daysBetween('2026-12-30', '2027-01-02'), 3);
      expect(isDay('2026-02-30'), isFalse);
      expect(isDay('2026-02-28'), isTrue);
      expect(isTime('24:00'), isFalse);
      expect(isTime('23:59'), isTrue);
    });

    test('a time has a one- or two-digit hour and two-digit minutes, as vault-core reads it', () {
      for (final time in ['0:00', '9:30', '09:30', '19:05', '23:59']) {
        expect(isTime(time), isTrue, reason: time);
      }
      for (final time in [
        '9:3',
        '009:30',
        '24:00',
        '25:00',
        '9:60',
        ':30',
        '9:',
        '+9:30',
        '9:30:00',
        '',
      ]) {
        expect(isTime(time), isFalse, reason: time);
      }
      expect(paddedTime('9:30'), '09:30');
      expect(paddedTime('10:00'), '10:00');
    });

    test('Week places timed events by length, overlapping ones side by side', () {
      final day = '2026-12-08';
      CalendarEvent at(String path, String time, [String? endTime]) =>
          CalendarEvent(path: path, title: path, date: day, end: day, time: time, endTime: endTime);
      final slots = timedSlots([
        _event('All day.md', day),
        at('Standup', '09:00', '09:15'),
        at('Review', '09:00'),
        at('Lunch', '12:00', '13:30'),
        at('Call', '12:30', '13:00'),
        at('Late', '13:30'),
      ]);
      String place(String path) {
        final slot = slots.singleWhere((each) => each.event.path == path);
        return '${slot.start}-${slot.end} ${slot.lane}/${slot.lanes}';
      }

      expect(slots, hasLength(5));
      // An hour without an end; at least 20 minutes tall.
      expect(place('Review'), '540-600 0/2');
      expect(place('Standup'), '540-560 1/2');
      expect(place('Lunch'), '720-810 0/2');
      expect(place('Call'), '750-780 1/2');
      // Starts as Lunch ends, so it has the column to itself.
      expect(place('Late'), '810-870 0/1');
    });

    test('events on a day include those it falls within, timed after all-day', () {
      final events = [
        _event('Late.md', '2026-12-08', time: '18:00'),
        _event('Trip.md', '2026-12-07', end: '2026-12-09'),
        _event('Other.md', '2026-12-10'),
      ];
      expect(
        [for (final event in eventsOn(events, '2026-12-08')) event.path],
        ['Trip.md', 'Late.md'],
      );
    });

    test('events on a day run in clock order, so 9:30 comes before 10:00', () {
      final events = [
        _event('Ten.md', '2026-12-08', time: '10:00'),
        _event('Half nine.md', '2026-12-08', time: '9:30'),
        _event('All day.md', '2026-12-08'),
      ];
      expect(
        [for (final event in eventsOn(events, '2026-12-08')) event.path],
        ['All day.md', 'Half nine.md', 'Ten.md'],
      );
    });
  });

  group('calendar state', () {
    test('a move keeps the length of a multi-day event and drops end from a one-day one', () async {
      final backend = FakeBackend()
        ..properties['Journal.md'] = {'date': '2026-12-08', 'end': '2026-12-10'}
        ..properties['Reading list.md'] = {'date': '2026-12-08'};
      final calendar = CalendarState(backend, today: () => '2026-12-08')..attach();
      await calendar.reload();
      final trip = calendar.data.value.events.firstWhere((each) => each.path == 'Journal.md');
      final day = calendar.data.value.events.firstWhere((each) => each.path == 'Reading list.md');

      final moving = calendar.moveEvent(trip, '2026-12-12');
      expect(calendar.data.value.events.first.date, '2026-12-12');
      await moving;
      await calendar.moveEvent(day, '2026-12-09');

      expect(backend.properties['Journal.md'], {'date': '2026-12-12', 'end': '2026-12-14'});
      expect(backend.properties['Reading list.md'], {'date': '2026-12-09'});
      expect(backend.propertyEdits.last.$2.last.valueJson, isNull);
      calendar.dispose();
    });

    test('a failed move goes back and says why', () async {
      final backend = FakeBackend()..properties['Journal.md'] = {'date': '2026-12-08'};
      final calendar = CalendarState(backend, today: () => '2026-12-08')..attach();
      await calendar.reload();
      backend.failEdit = 'The page changed elsewhere.';

      await calendar.moveEvent(calendar.data.value.events.single, '2026-12-11');

      expect(calendar.data.value.events.single.date, '2026-12-08');
      expect(calendar.failure.value, '“Journal” wasn’t moved. The page changed elsewhere.');
      calendar.dispose();
    });

    test('calendar read error clears after a good reload', () async {
      final backend = _UnreadableCalendar()
        ..properties['Journal.md'] = {'date': '2026-12-08'}
        ..failReads = 1;
      final calendar = CalendarState(backend, today: () => '2026-12-08');

      await calendar.reload();
      expect(calendar.failure.value, 'Couldn’t read the calendar. The index is busy.');
      expect(calendar.readFailed, isTrue);

      await calendar.reload();
      expect(calendar.failure.value, isNull);
      expect(calendar.data.value.events.single.path, 'Journal.md');
      calendar.dispose();
    });

    test('a good read leaves a newer move failure showing', () async {
      final backend = _UnreadableCalendar()
        ..properties['Journal.md'] = {'date': '2026-12-08'}
        ..failReads = 1;
      final calendar = CalendarState(backend, today: () => '2026-12-08');
      await calendar.reload();
      await calendar.reload();
      backend.failEdit = 'The page changed elsewhere.';
      await calendar.moveEvent(calendar.data.value.events.single, '2026-12-11');

      await calendar.reload();
      expect(calendar.failure.value, '“Journal” wasn’t moved. The page changed elsewhere.');
      expect(calendar.readFailed, isFalse);
      calendar.dispose();
    });

    test('a tick writes at the task’s rev and keeps the new one', () async {
      final backend = FakeBackend()
        ..tasks.add(
          const CalendarTask(
            path: 'Journal.md',
            title: 'Journal',
            rev: 'r1',
            line: 4,
            text: 'Call the bank',
            date: '2026-12-01',
            done: false,
          ),
        );
      final calendar = CalendarState(backend, today: () => '2026-12-08')..attach();
      await calendar.reload();
      expect(calendar.data.value.overdue, hasLength(1));

      await calendar.tick(calendar.data.value.overdue.single, true);

      expect(backend.tasks.single.done, isTrue);
      expect(calendar.data.value.overdue.single.rev, 'r1+');
      calendar.dispose();
    });
  });

  testWidgets('the month shows dated pages, and an event’s popover opens its page', (tester) async {
    await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);

    expect(find.byType(CalendarView), findsOneWidget);
    expect(find.text('09:30 Journal'), findsOneWidget);
    // A two-day event shows on both its days, unless the second falls in the next month.
    expect(find.text('Reading list'), findsAtLeastNWidgets(1));

    await tester.tap(find.text('09:30 Journal'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Open page'));
    await tester.pumpAndSettle();
    expect(find.text('Body of Journal.'), findsOneWidget);
  });

  testWidgets('a calendar read error offers Try again, which reads again and clears it', (
    tester,
  ) async {
    final backend = _UnreadableCalendar()
      ..properties['Journal.md'] = {'date': todayDay(), 'time': '09:30'}
      ..failReads = 1;
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);

    expect(find.text('Couldn’t read the calendar. The index is busy.'), findsOneWidget);
    expect(find.text('09:30 Journal'), findsNothing);
    final reads = backend.calendarReads.length;

    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();

    expect(backend.calendarReads, hasLength(reads + 1));
    expect(find.text('Couldn’t read the calendar. The index is busy.'), findsNothing);
    expect(find.text('Try again'), findsNothing);
    expect(find.text('09:30 Journal'), findsOneWidget);
  });

  testWidgets('a failed move says why without offering Try again', (tester) async {
    final backend = _dated();
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);
    backend.failEdit = 'The page changed elsewhere.';
    final state = tester.widget<CalendarView>(find.byType(CalendarView)).workspace.calendar;

    await state.moveEvent(
      state.data.value.events.firstWhere((each) => each.path == 'Journal.md'),
      addDays(todayDay(), 1),
    );
    await tester.pumpAndSettle();

    expect(find.text('“Journal” wasn’t moved. The page changed elsewhere.'), findsOneWidget);
    expect(find.text('Try again'), findsNothing);
  });

  testWidgets('a short window shows fewer chips in a busy day, and nothing overflows', (
    tester,
  ) async {
    final today = todayDay();
    final backend = FakeBackend();
    for (final path in ['Journal.md', 'Reading list.md', 'Projects.md', 'Projects/Native app.md']) {
      backend.properties[path] = {'date': today};
    }
    await pumpShell(tester, backend: backend, size: const Size(1200, 560));
    await _openCalendar(tester);

    expect(tester.takeException(), isNull);
    expect(find.textContaining(RegExp(r'^\+\d more$')), findsOneWidget);
    expect(find.byType(EventChip).evaluate().length, lessThan(3));
  });

  testWidgets('Next and Today turn the month, and Week and Agenda list the same events', (
    tester,
  ) async {
    final backend = await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);
    final today = todayDay();

    await tester.tap(find.bySemanticsLabel('Next month'));
    await tester.pumpAndSettle();
    final weekStart = shellWorkspace(tester).calendar.weekStart;
    expect(backend.calendarReads.last.$1, monthDays(addMonths(today, 1), weekStart).first);
    await tester.tap(find.text('Today'));
    await tester.pumpAndSettle();
    expect(find.text('09:30 Journal'), findsOneWidget);

    await tester.tap(find.text('Week'));
    await tester.pumpAndSettle();
    // An hour-long block has room for the time above the title.
    expect(find.text('09:30\nJournal'), findsOneWidget);
    // Opened at 7:00, an hour-long block sits two and a half hours down, under its hour.
    final hour = tester.getTopLeft(find.text('09:00')).dy + 7;
    final block = tester.getRect(
      find.ancestor(of: find.text('09:30\nJournal'), matching: find.byType(Positioned)).first,
    );
    expect(block.top, closeTo(hour + 22 + 1, 1));
    expect(block.height, closeTo(44 - 2, 1));
    await tester.tap(find.text('Agenda'));
    await tester.pumpAndSettle();
    expect(find.text('09:30 Journal'), findsOneWidget);
    expect(find.textContaining('today'), findsWidgets);
  });

  testWidgets('switching the mode crossfades the two views, then leaves the new one', (
    tester,
  ) async {
    await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);
    final month = _modeView(CalendarMode.month);
    final week = _modeView(CalendarMode.week);
    expect(month, findsOneWidget);

    await tester.tap(find.text('Week'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 60));
    expect(month, findsOneWidget);
    expect(week, findsOneWidget);

    await tester.pumpAndSettle();
    expect(month, findsNothing);
    expect(week, findsOneWidget);
  });

  testWidgets('switching the mode under reduced motion swaps the view at once', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
      disableAnimations: true,
    );
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);

    await tester.tap(find.text('Week'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 1));
    expect(_modeView(CalendarMode.month), findsNothing);
    expect(_modeView(CalendarMode.week), findsOneWidget);
  });

  testWidgets('Week shows long titles in narrow overlapping blocks, whole on hover', (
    tester,
  ) async {
    final today = todayDay();
    const long = 'Quarterly planning review with the whole design team';
    final backend = FakeBackend()
      ..properties['$long.md'] = {'date': today, 'time': '10:00', 'end_time': '11:30'}
      ..properties['Standup.md'] = {'date': today, 'time': '10:00', 'end_time': '10:30'}
      ..properties['Lunch.md'] = {'date': today, 'time': '10:15', 'end_time': '11:00'};
    backend.pages['local']!.addAll({
      '$long.md': long,
      'Standup.md': 'Standup',
      'Lunch.md': 'Lunch',
    });
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);
    await tester.tap(find.text('Week'));
    await tester.pumpAndSettle();

    // Three lanes in a seventh of the view, too narrow for the time: the title takes every
    // line the block holds, cut with an ellipsis only where the block ends.
    final title = find.descendant(of: find.byType(EventChip), matching: find.text(long));
    expect(title, findsOneWidget);
    final text = tester.widget<Text>(title);
    expect(text.overflow, TextOverflow.ellipsis);
    final block = tester.getRect(find.ancestor(of: title, matching: find.byType(Positioned)).first);
    expect(text.maxLines, ((block.height - 8) / (12 * 1.3)).floor());
    expect(text.maxLines, greaterThan(2));
    // A half-hour block keeps its one line for the title too.
    expect(
      find.descendant(of: find.byType(EventChip), matching: find.text('Standup')),
      findsOneWidget,
    );

    expect(find.byTooltip('10:00 $long'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('^10:00 $long, ')), findsOneWidget);
  });

  testWidgets('the + on a day makes a dated page and offers to open it', (tester) async {
    final backend = await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);

    await tester.tap(find.bySemanticsLabel(RegExp('^New event on ')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Make event'));
    await tester.pumpAndSettle();
    expect(find.text('Give the event a title.'), findsOneWidget);

    final title = find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField));
    await tester.enterText(title, 'Dentist');
    await tester.tap(find.bySemanticsLabel('Time: empty. Change Time'));
    await tester.pumpAndSettle();
    await _pickTime(tester, '2pm');
    expect(find.bySemanticsLabel(RegExp(r'^Time: 2:00 PM')), findsOneWidget);
    await tester.tap(find.text('Make event'));
    await tester.pumpAndSettle();

    expect(backend.properties['Dentist.md'], {'date': todayDay(), 'time': '14:00'});
    expect(find.text('14:00 Dentist'), findsOneWidget);
    expect(find.text('Made the event Dentist.'), findsOneWidget);
  });

  group('adding to a day in one step', () {
    Finder cell(String day) => find.byWidgetPredicate((w) => w is DayCell && w.day == day);
    Finder plusOn(String day) =>
        find.descendant(of: cell(day), matching: find.bySemanticsLabel(RegExp('^New event on ')));
    final tomorrow = addDays(todayDay(), 1);

    Future<void> makeEvent(WidgetTester tester, String title) async {
      await tester.enterText(
        find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField)),
        title,
      );
      await tester.tap(find.text('Make event'));
      await tester.pumpAndSettle();
    }

    testWidgets('a + shows on the day under the pointer and goes when it leaves', (tester) async {
      final semantics = tester.ensureSemantics();
      final backend = await pumpShell(tester, backend: _dated());
      await _openCalendar(tester);
      expect(plusOn(tomorrow), findsNothing);

      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      await mouse.moveTo(tester.getCenter(cell(tomorrow)));
      await tester.pumpAndSettle();
      expect(plusOn(tomorrow), findsOneWidget);

      await mouse.moveTo(Offset.zero);
      await tester.pumpAndSettle();
      expect(plusOn(tomorrow), findsNothing);

      await mouse.moveTo(tester.getCenter(cell(tomorrow)));
      await tester.pumpAndSettle();
      await tester.tap(plusOn(tomorrow));
      await tester.pumpAndSettle();
      await makeEvent(tester, 'Dentist');
      expect(backend.properties['Dentist.md'], {'date': tomorrow});
      semantics.dispose();
    });

    testWidgets('Tab to a day shows its +, and the next Tab reaches it', (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpShell(tester, backend: _dated());
      await _openCalendar(tester);
      final words = MaterialLocalizations.of(tester.element(find.byType(CalendarView)))
          .formatFullDate(dayToUtc(tomorrow));
      final day = find.bySemanticsLabel(RegExp('^${RegExp.escape(words)}, '));
      bool isFocused(Finder finder) =>
          tester.getSemantics(finder).getSemanticsData().flagsCollection.isFocused ==
          Tristate.isTrue;
      for (var tabs = 0; tabs < 300 && !isFocused(day); tabs++) {
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.pump();
      }
      await tester.pumpAndSettle();
      expect(plusOn(tomorrow), findsOneWidget);

      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(find.text('A page dated $words.'), findsOneWidget);
      semantics.dispose();
    });

    testWidgets('a double-click on a day makes an event there, a single click only picks it', (
      tester,
    ) async {
      final backend = await pumpShell(tester, backend: _dated());
      await _openCalendar(tester);
      final calendar = shellWorkspace(tester).calendar;
      final at = tester.getCenter(cell(tomorrow));

      await tester.tapAt(at);
      await tester.pump(const Duration(milliseconds: 400));
      expect(calendar.cursor.value, tomorrow);
      expect(find.byType(PanelCard), findsNothing);

      // Two clicks too far apart in time stay two single clicks.
      await tester.tapAt(at);
      await tester.pump(const Duration(milliseconds: 400));
      await tester.tapAt(at);
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.byType(PanelCard), findsNothing);

      await tester.tapAt(at);
      await tester.pump(const Duration(milliseconds: 100));
      await tester.tapAt(at);
      await tester.pumpAndSettle();
      await makeEvent(tester, 'Picnic');
      expect(backend.properties['Picnic.md'], {'date': tomorrow});
      expect(calendar.cursor.value, tomorrow);
    });

    testWidgets('a double-click on a day leaves focus in the dialog it opens', (tester) async {
      await pumpShell(tester, backend: _dated());
      await _openCalendar(tester);
      final at = tester.getCenter(cell(tomorrow));

      await tester.tapAt(at);
      await tester.pump(const Duration(milliseconds: 100));
      await tester.tapAt(at);
      await tester.pumpAndSettle();

      final title = find.descendant(
        of: find.byType(PanelCard),
        matching: find.byType(EditableText),
      );
      expect(tester.widget<EditableText>(title).focusNode.hasPrimaryFocus, isTrue);
    });

    testWidgets('a double-click on an event opens it and does not make another', (tester) async {
      await pumpShell(tester, backend: _dated());
      await _openCalendar(tester);
      final chip = find.descendant(of: cell(todayDay()), matching: find.byType(EventChip));

      await tester.tap(chip);
      await tester.pump(const Duration(milliseconds: 100));
      // The first click's popover is already over it.
      await tester.tap(chip, warnIfMissed: false);
      await tester.pumpAndSettle();

      expect(find.text('Make event'), findsNothing);
    });

    testWidgets('a tap on a day shows its +, which keeps a finger’s target', (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpShell(tester, backend: _dated());
      await _openCalendar(tester);
      expect(plusOn(tomorrow), findsNothing);

      await tester.tapAt(tester.getCenter(cell(tomorrow)));
      await tester.pumpAndSettle();

      expect(plusOn(tomorrow), findsOneWidget);
      final size = tester.getSize(
        find.descendant(of: cell(tomorrow), matching: find.byKey(const ValueKey('plus'))),
      );
      expect(size.shortestSide, greaterThanOrEqualTo(44));
      semantics.dispose();
    });

    for (final (slot, time) in [(0, '00:00'), (1, '00:30'), (27, '13:30'), (47, '23:30')]) {
      test('half hour $slot starts at $time', () => expect(slotTime(slot), time));
    }

    testWidgets('a click on an hour of the week makes an event at its time', (tester) async {
      final semantics = tester.ensureSemantics();
      final backend = await pumpShell(tester, backend: _dated());
      await _openCalendar(tester);
      await tester.tap(find.text('Week'));
      await tester.pumpAndSettle();
      final grid = tester.getRect(find.byType(HourGrid));
      final column = (grid.width - hourGutter) / 7;
      final days = weekDays(todayDay(), shellWorkspace(tester).calendar.weekStart);
      final x = grid.left + hourGutter + (days.indexOf(todayDay()) + 0.5) * column;
      // The grid opens at 7:00, so 13:15 is 6 and a quarter hours down.
      final y = grid.top + 6.25 * hourHeight;

      await tester.tapAt(Offset(x, y));
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel(RegExp(r'^Time: 1:00 PM')), findsOneWidget);
      await makeEvent(tester, 'Walk');

      expect(backend.properties['Walk.md'], {'date': todayDay(), 'time': '13:00'});
      expect(shellWorkspace(tester).calendar.cursor.value, todayDay());
      semantics.dispose();
    });
  });

  testWidgets('a new event has no typed date or time, and an end must follow the start', (
    tester,
  ) async {
    final backend = await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);
    await tester.tap(find.bySemanticsLabel(RegExp('^New event on ')));
    await tester.pumpAndSettle();

    // Dates and times are picked, so the only text field is the title.
    final panel = find.byType(PanelCard);
    expect(find.descendant(of: panel, matching: find.byType(TextField)), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp(r'^Date: (?!empty)')), findsOneWidget);
    expect(find.bySemanticsLabel('Time: empty. Change Time'), findsOneWidget);
    expect(find.text('All day'), findsOneWidget);

    await tester.enterText(find.descendant(of: panel, matching: find.byType(TextField)), 'Lunch');
    await tester.tap(find.bySemanticsLabel('Ends: empty. Change Ends'));
    await tester.pumpAndSettle();
    await _pickTime(tester, '1pm');
    await tester.tap(find.text('Make event'));
    await tester.pumpAndSettle();
    expect(find.text('Add a start time before an end time.'), findsOneWidget);

    await tester.tap(find.bySemanticsLabel('Time: empty. Change Time'));
    await tester.pumpAndSettle();
    await _pickTime(tester, '2pm');
    await tester.tap(find.text('Make event'));
    await tester.pumpAndSettle();
    expect(find.text('The end time must be after the start.'), findsOneWidget);

    // A time can be taken off again.
    await tester.tap(find.bySemanticsLabel('Clear Ends'));
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('Ends: empty. Change Ends'), findsOneWidget);
    await tester.tap(find.text('Make event'));
    await tester.pumpAndSettle();
    expect(backend.properties['Lunch.md'], {'date': todayDay(), 'time': '14:00'});
  });

  group('a new event opened at a one-digit hour', () {
    // Opens New event on today at `start`, titled Call, with `end` picked as its end.
    Future<FakeBackend> openWith(WidgetTester tester, String start, String end) async {
      final backend = await pumpShell(tester, backend: _dated());
      await _openCalendar(tester);
      final workspace = shellWorkspace(tester);
      showNewEvent(
        tester.element(find.byType(CalendarView)),
        day: todayDay(),
        calendar: workspace.calendar,
        workspace: workspace,
        time: start,
      );
      await tester.pumpAndSettle();
      await tester.enterText(
        find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField)),
        'Call',
      );
      await tester.tap(find.bySemanticsLabel('Ends: empty. Change Ends'));
      await tester.pumpAndSettle();
      await _pickTime(tester, end);
      await tester.tap(find.text('Make event'));
      await tester.pumpAndSettle();
      return backend;
    }

    testWidgets('a 9:30 start with a 10:00 end is made', (tester) async {
      final backend = await openWith(tester, '9:30', '10:00');
      expect(find.text('The end time must be after the start.'), findsNothing);
      expect(backend.properties['Call.md'], {
        'date': todayDay(),
        'time': '9:30',
        'end_time': '10:00',
      });
    });

    testWidgets('a 10:00 start with a 9:30 end is refused', (tester) async {
      final backend = await openWith(tester, '10:00', '9:30');
      expect(find.text('The end time must be after the start.'), findsOneWidget);
      expect(backend.properties['Call.md'], isNull);
    });

    testWidgets('an end equal to a 9:30 start is refused', (tester) async {
      final backend = await openWith(tester, '9:30', '9:30');
      expect(find.text('The end time must be after the start.'), findsOneWidget);
      expect(backend.properties['Call.md'], isNull);
    });
  });

  testDesktop('an event dragged to another day moves there', (tester) async {
    final backend = await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);
    await tester.tap(find.text('Week'));
    await tester.pumpAndSettle();

    final chip = find.text('09:30\nJournal');
    final from = tester.getCenter(chip);
    final gesture = await tester.startGesture(from);
    await tester.pump(const Duration(milliseconds: 50));
    // One week column over, which is the next day unless today ends the week.
    // A lone block spans its column but for 2 px either side and a 2 px gap.
    final columns =
        tester.getSize(find.ancestor(of: chip, matching: find.byType(EventChip))).width + 6;
    // The week's last day, as the locale starts it, has no column after it.
    final lastDay = (shellWorkspace(tester).calendar.weekStart + 6) % 7;
    final step = weekday(todayDay()) == lastDay ? -1 : 1;
    await gesture.moveBy(Offset(columns * step / 2, 0));
    await gesture.moveBy(Offset(columns * step / 2, 0));
    await gesture.up();
    await tester.pumpAndSettle();

    expect(backend.properties['Journal.md']!['date'], addDays(todayDay(), step));
  });

  testWidgets('an event chip reads as its words and day, with how to move it as a hint', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);

    final chip = tester.getSemantics(find.bySemanticsLabel(RegExp('^09:30 Journal, ')));
    expect(chip.label, isNot(contains('Alt')));
    expect(chip.hint, 'Alt and arrows move it.');
    semantics.dispose();
  });

  testWidgets('a day is a button: Tab reaches it, and Enter puts the cursor there', (tester) async {
    final semantics = tester.ensureSemantics();
    await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);
    final calendar = shellWorkspace(tester).calendar;
    final tomorrow = addDays(calendar.cursor.value, 1);
    final words = MaterialLocalizations.of(tester.element(find.byType(CalendarView)))
        .formatFullDate(dayToUtc(tomorrow));
    final cell = find.bySemanticsLabel(RegExp('^${RegExp.escape(words)}, '));
    bool focused() =>
        tester.getSemantics(cell).getSemanticsData().flagsCollection.isFocused == Tristate.isTrue;

    expect(tester.getSemantics(cell).getSemanticsData().flagsCollection.isButton, isTrue);
    for (var tabs = 0; tabs < 300 && !focused(); tabs++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
    }
    expect(focused(), isTrue);

    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(calendar.cursor.value, tomorrow);
    semantics.dispose();
  });

  testWidgets('a day names its events to a screen reader and keeps its chips as their own', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);
    final words = MaterialLocalizations.of(tester.element(find.byType(CalendarView)))
        .formatFullDate(dayToUtc(todayDay()));

    final day = tester.getSemantics(find.bySemanticsLabel(RegExp('^$words, today, ')));
    expect(day.label, '$words, today, 1 event');
    expect(find.bySemanticsLabel(RegExp('^09:30 Journal, ')), findsOneWidget);
    semantics.dispose();
  });

  group('on a phone at twice the text size', () {
    // Opens the Calendar in `mode` on a 360 px screen at text scale 2.0 and returns the layout
    // errors reported, as text. The phone bar below is the shell's to fit, so tests read only
    // those from the Calendar and the strip it holds.
    Future<List<String>> openAt(WidgetTester tester, CalendarMode mode) async {
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final reports = <String>[];
      final handler = FlutterError.onError;
      FlutterError.onError = (details) => reports.add(details.toString());
      addTearDown(() => FlutterError.onError = handler);
      await pumpShell(tester, backend: _dated(), size: const Size(360, 800));
      shellWorkspace(tester)
        ..openCalendar()
        ..calendar.setMode(mode);
      await tester.pumpAndSettle();
      FlutterError.onError = handler;
      return [
        for (final report in reports)
          if (report.contains('/ui/calendar/') || report.contains('choice_strip.dart')) report,
      ];
    }

    for (final mode in CalendarMode.values) {
      testWidgets('the ${mode.name} view has no overflow', (tester) async {
        expect(await openAt(tester, mode), isEmpty);
      });
    }

    testWidgets('an empty Agenda keeps its words and New event in one row', (tester) async {
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final reports = <String>[];
      final handler = FlutterError.onError;
      FlutterError.onError = (details) => reports.add(details.toString());
      addTearDown(() => FlutterError.onError = handler);
      await pumpShell(tester, size: const Size(360, 800));
      shellWorkspace(tester)
        ..openCalendar()
        ..calendar.setMode(CalendarMode.agenda);
      await tester.pumpAndSettle();
      FlutterError.onError = handler;

      expect(find.text('Nothing planned in these 30 days.'), findsOneWidget);
      expect(reports.where((report) => report.contains('/ui/calendar/')), isEmpty);
    });
  });

  testWidgets('an overdue task in the Agenda says its due day in words', (tester) async {
    final due = addDays(todayDay(), -3);
    final backend = FakeBackend()
      ..tasks.add(
        CalendarTask(
          path: 'Journal.md',
          title: 'Journal',
          rev: 'r1',
          line: 4,
          text: 'Call the bank',
          date: due,
          done: false,
        ),
      );
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);
    await tester.tap(find.text('Agenda'));
    await tester.pumpAndSettle();

    final words = MaterialLocalizations.of(tester.element(find.byType(CalendarView)))
        .formatFullDate(dayToUtc(due));
    expect(find.textContaining('due $words', findRichText: true), findsOneWidget);
    expect(find.textContaining('due $due', findRichText: true), findsNothing);
  });

  testWidgets('a new event’s title answers its complaint, and an end shows No end until set', (
    tester,
  ) async {
    await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);
    await tester.tap(find.bySemanticsLabel(RegExp('^New event on ')));
    await tester.pumpAndSettle();
    expect(find.text('No end'), findsOneWidget);

    await tester.tap(find.text('Make event'));
    await tester.pumpAndSettle();
    expect(find.text('Give the event a title.'), findsOneWidget);

    final title = find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField));
    await tester.enterText(title, 'D');
    await tester.pump();
    expect(find.text('Give the event a title.'), findsNothing);
  });

  testWidgets('Alt+Right moves the focused event a day on', (tester) async {
    final backend = await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);
    Focus.of(tester.element(find.text('09:30 Journal'))).requestFocus();
    await tester.pump();

    await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    await tester.pumpAndSettle();

    expect(backend.properties['Journal.md']!['date'], addDays(todayDay(), 1));
  });

  testWidgets('the Menu key on a focused event opens a menu that details or moves it', (
    tester,
  ) async {
    final backend = await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);
    Focus.of(tester.element(find.text('09:30 Journal'))).requestFocus();
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.contextMenu);
    await tester.pumpAndSettle();
    expect(find.text('Show details'), findsOneWidget);
    await tester.tap(find.text('Move a week later'));
    await tester.pumpAndSettle();

    expect(backend.properties['Journal.md']!['date'], addDays(todayDay(), 7));
  });

  testWidgets('switching the month rebuilds the grid, not the sidebar or the tabs', (tester) async {
    await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);

    final counts = BuildCounts()..start();
    await tester.tap(find.bySemanticsLabel('Next month'));
    await tester.pumpAndSettle();
    counts.stop();

    expect(counts.of(Sidebar), 0);
    expect(counts.of(TabStrip), 0);
    expect(counts.of(CalendarView), 0);
  });

  testWidgets('moving the day cursor redraws only the two days it moves between', (tester) async {
    await pumpShell(tester, backend: _dated());
    await _openCalendar(tester);
    final calendar = shellWorkspace(tester).calendar;
    // Mid-month, as leaving the month turns the grid.
    final month = todayDay().substring(0, 8);
    calendar.cursor.value = '${month}14';
    await tester.pumpAndSettle();
    expect(find.byType(EventChip), findsWidgets);

    final counts = BuildCounts()..start();
    calendar.moveCursor('${month}15');
    await tester.pumpAndSettle();
    counts.stop();

    expect(counts.of(ValueSelector<String, bool>), 2);
    expect(counts.of(EventChip), 0);
  });
}
