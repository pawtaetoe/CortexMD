// The Calendar in every window and at large text: whole day numbers, events with letters to
// read, weeks tall enough for one, a + that covers nothing, and the list of calendars beside
// the days only where there is room for both.
import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/ui/calendar/calendar_list_panel.dart';
import 'package:cortexmd/src/ui/calendar/day_cell.dart';
import 'package:cortexmd/src/ui/calendar/event_chip.dart';
import 'package:cortexmd/src/ui/calendar/month_grid.dart';
import 'package:cortexmd/src/ui/calendar/week_columns.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/shown_text.dart';
import 'support/sweep.dart';

const _widths = <double>[320, 390, 740, 834, 1024, 1280, 1920];
const _leastWindow = 640.0;
const _landscape = Size(740, 360);
const _eventNames = ['Quarterly planning', 'Budget review', 'Offsite travel', 'Release notes'];

// Four events today, so a day has more than it shows.
FakeBackend _busy() {
  final fake = FakeBackend();
  for (final (at, name) in _eventNames.indexed) {
    fake.pages['local']!['$name.md'] = name;
    fake.properties['$name.md'] = {'date': todayDay(), if (at > 0) 'time': '1$at:00'};
  }
  return fake;
}

Future<void> _open(
  WidgetTester tester, {
  CalendarMode mode = CalendarMode.month,
  Size size = const Size(1440, 900),
}) async {
  await pumpShell(tester, backend: _busy(), size: size);
  final workspace = shellWorkspace(tester)..openCalendar();
  workspace.calendar.setMode(mode);
  await tester.pumpAndSettle();
}

// Found off the screen too: a short window leaves the days a scroll away.
Finder _day(String day) => find.byWidgetPredicate(
  (widget) => widget is MonthDay && widget.day == day,
  skipOffstage: false,
);

Finder _in(Finder view, Type kind) => find.descendant(
  of: view,
  matching: find.byType(kind, skipOffstage: false),
  skipOffstage: false,
);

// Each number on one line, inside its own box.
void _expectWholeNumbers(WidgetTester tester, String at) {
  final numbers = find.byType(DayNumber, skipOffstage: false);
  expect(numbers, findsWidgets, reason: at);
  for (var index = 0; index < numbers.evaluate().length; index++) {
    final box = tester.renderObject<RenderBox>(numbers.at(index)).size;
    final text = paragraphOf(tester, numbers.at(index));
    expect(text.textSize.width, lessThanOrEqualTo(box.width), reason: at);
    expect(text.textSize.height, lessThanOrEqualTo(box.height), reason: at);
  }
}

void main() {
  setUpAll(loadAppFonts);

  testWidgets('a month shows whole numbers, an event and how many more', (tester) async {
    await sweep(
      tester,
      open: () => _open(tester),
      widths: _widths,
      leastDesktop: _leastWindow,
      check: (at) async {
        _expectWholeNumbers(tester, at);
        final today = _day(todayDay());
        final cell = tester.getRect(today);
        expect(_in(today, EventChip), findsWidgets, reason: at);
        final more = find.descendant(
          of: today,
          matching: find.textContaining(RegExp(r'^\+\d'), skipOffstage: false),
          skipOffstage: false,
        );
        // A tall enough window has room for them all.
        for (final _ in more.evaluate()) {
          expect(tester.getRect(more).bottom, lessThanOrEqualTo(cell.bottom), reason: at);
          expect(paragraphOf(tester, more).didExceedMaxLines, isFalse, reason: at);
        }
        expect(more.evaluate().length + _in(today, EventChip).evaluate().length, greaterThan(1));
        final plus = _in(today, Icon);
        if (plus.evaluate().isEmpty) return;
        expect(
          tester.getRect(plus.first).overlaps(tester.getRect(_in(today, DayNumber))),
          isFalse,
          reason: at,
        );
      },
    );
  });

  testWidgets('a week shows whole numbers at a readable size', (tester) async {
    await sweep(
      tester,
      open: () => _open(tester, mode: CalendarMode.week),
      widths: const [360, 740, 834, 1280],
      leastDesktop: _leastWindow,
      check: (at) async {
        _expectWholeNumbers(tester, at);
        // As drawn, however much its column shrinks it.
        final number = find.byType(DayNumber, skipOffstage: false).first;
        expect(tester.getRect(number).height, greaterThan(18), reason: at);
      },
    );
  });

  testWidgets('a week’s event shows its time wherever that fits, in one piece', (tester) async {
    await _open(tester, mode: CalendarMode.week);
    final blocks = find.byWidgetPredicate(
      (widget) => widget is EventChip && widget.fills,
      skipOffstage: false,
    );
    final seen = <bool>{};
    for (var width = 1280.0; width >= 320; width -= 20) {
      tester.view.physicalSize = Size(width, 900);
      await tester.pumpAndSettle();
      expect(blocks, findsNWidgets(3), reason: '$width');
      for (var index = 0; index < 3; index++) {
        final time = tester.widget<EventChip>(blocks.at(index)).event.time!;
        final text = paragraphOf(tester, blocks.at(index));
        final drawn = TextPainter(
          text: TextSpan(text: time, style: text.text.style),
          textDirection: TextDirection.ltr,
        )..layout();
        final fits = drawn.width <= text.constraints.maxWidth;
        drawn.dispose();
        expect(text.text.toPlainText().startsWith(time), fits, reason: '$width');
        if (fits) {
          final selection = TextSelection(baseOffset: 0, extentOffset: time.length);
          final tops = text.getBoxesForSelection(selection).map((box) => box.top).toSet();
          expect(tops, hasLength(1), reason: '$width');
        }
        seen.add(fits);
      }
    }
    expect(seen, {true, false});
  });

  for (final width in const [800.0, 834.0, 1024.0]) {
    testWidgets('an event shows letters of its name ${width.toInt()} wide', (tester) async {
      await _open(tester, size: Size(width, 768));
      final chips = _in(_day(todayDay()), EventChip);
      expect(chips, findsWidgets);
      for (var index = 0; index < chips.evaluate().length; index++) {
        expect(shownLetters(paragraphOf(tester, chips.at(index))), greaterThanOrEqualTo(4));
      }
    });
  }

  for (final scale in const [1.0, 2.0]) {
    testWidgets('the last week of a short window is a scroll away at ${scale}x', (tester) async {
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await _open(tester, size: _landscape);
      final calendar = shellWorkspace(tester).calendar;
      // The last week's first day; the compose button floats over its last.
      final last = _day(monthDays(calendar.day.value, calendar.weekStart)[35]);

      // The number, and an event of its height under it.
      expect(tester.getSize(last).height, greaterThanOrEqualTo(48 * scale));
      for (var swipe = 0; swipe < 30 && last.hitTestable().evaluate().isEmpty; swipe++) {
        await tester.dragFrom(const Offset(300, 180), const Offset(0, -100));
        await tester.pumpAndSettle();
      }
      expect(last.hitTestable(), findsOneWidget);
      // Quick swipes aren't a double-tap.
      expect(find.text('Make event'), findsNothing);
    });
  }

  testDesktop('the cursor’s week scrolls into view, the weekdays’ names staying', (tester) async {
    await _open(tester, size: const Size(900, 420));
    final calendar = shellWorkspace(tester).calendar;
    final days = monthDays(calendar.day.value, calendar.weekStart);
    final name = find
        .descendant(of: find.byType(MonthGrid), matching: find.byType(ExcludeSemantics))
        .first;
    final nameAt = tester.getRect(name);
    expect(tester.getSize(_day(days.first)).height, greaterThan(48));

    for (final day in [days.first, days.last]) {
      calendar.cursor.value = day;
      await tester.pumpAndSettle();
      final grid = tester.getRect(find.byType(MonthGrid));
      final cell = tester.getRect(_day(day));
      expect(cell.top, greaterThanOrEqualTo(grid.top), reason: day);
      // Rounding aside.
      expect(cell.bottom, lessThanOrEqualTo(grid.bottom + 0.01), reason: day);
    }
    expect(tester.getRect(name), nameAt);
  });

  testWidgets('a tap on an event under the + opens the event', (tester) async {
    await _open(tester, size: const Size(834, 1112));
    final calendar = shellWorkspace(tester).calendar;
    calendar.cursor.value = todayDay();
    await tester.pumpAndSettle();
    final today = _day(todayDay());
    expect(find.descendant(of: today, matching: find.byKey(const ValueKey('plus'))), findsOne);

    await tester.tapAt(tester.getTopRight(_in(today, EventChip).first) + const Offset(-8, 6));
    await tester.pumpAndSettle();

    expect(find.text('Make event'), findsNothing);
    expect(find.text('Open page'), findsOneWidget);
  });

  testDesktop('the list of calendars shows beside the days only where both fit', (tester) async {
    await _open(tester, size: const Size(1280, 800), mode: CalendarMode.week);
    expect(find.byType(CalendarListPanel), findsOneWidget);
    final hours = tester.state(find.byType(HourGrid));

    tester.view.physicalSize = const Size(1024, 768);
    await tester.pumpAndSettle();
    expect(find.byType(CalendarListPanel), findsNothing);
    // The hours keep their place.
    expect(tester.state(find.byType(HourGrid)), same(hours));

    await tester.tap(find.text('Calendars'));
    await tester.pumpAndSettle();
    expect(find.text('New calendar'), findsOneWidget);
  });
}
