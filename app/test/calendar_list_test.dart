// Shared calendars in the Calendar (Phase E2): the list that shows and hides them per device,
// their colours, the calendar picker in New event, one calendar on its own, and Share on a
// calendar page.
import 'dart:math' as math;
import 'dart:ui' show CheckedState, SemanticsAction;

import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/rust/api/app.dart' show MovedPage;
import 'package:cortexmd/src/rust/api/views.dart';
import 'package:cortexmd/src/state/calendar_list.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/calendar/calendar_dialogs.dart';
import 'package:cortexmd/src/ui/calendar/calendar_list_panel.dart';
import 'package:cortexmd/src/ui/calendar/calendar_view.dart';
import 'package:cortexmd/src/ui/kit/motion.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/share/share_dialog.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

CalendarEvent _event(String path, {String? calendar}) => CalendarEvent(
  path: path,
  title: path,
  date: '2026-12-15',
  end: '2026-12-15',
  calendar: calendar,
);

// Two Local calendars (Family teal, Work blue), two Server ones (Band violet and editable,
// Choir pink and view-only) and a dated page in none, each event on its own day.
FakeBackend _calendars() {
  final today = todayDay();
  final backend = FakeBackend(paired: true);
  final local = backend.pages['local']!;
  final server = backend.pages['server']!;
  local['Family.md'] = 'Family';
  local['Family/Dinner.md'] = 'Dinner';
  local['Work.md'] = 'Work';
  local['Work/Standup.md'] = 'Standup';
  server['server:Band.md'] = 'Band';
  server['server:Band/Rehearsal.md'] = 'Rehearsal';
  server['server:Choir.md'] = 'Choir';
  backend.properties
    ..['Family.md'] = {'calendar': true, 'color': 'teal'}
    ..['Family/Dinner.md'] = {'date': today, 'time': '19:00'}
    ..['Work.md'] = {'calendar': true, 'color': 'blue'}
    ..['Work/Standup.md'] = {'date': addDays(today, 1), 'time': '09:00'}
    ..['server:Band.md'] = {'calendar': true, 'color': 'violet'}
    ..['server:Band/Rehearsal.md'] = {'date': addDays(today, 2), 'time': '20:00'}
    ..['server:Choir.md'] = {'calendar': true, 'color': 'pink'}
    ..['Journal.md'] = {'date': addDays(today, 3), 'time': '08:00'};
  backend.calendarAccess
    ..['server:Band.md'] = (true, CalendarLevel.edit)
    ..['server:Choir.md'] = (true, CalendarLevel.view);
  return backend;
}

FakeBackend calendarsForProbe() => _calendars();

Future<void> _openCalendar(WidgetTester tester) async {
  await tester.tap(find.text('Calendar'));
  await tester.pumpAndSettle();
}

// A calendar's row in the list, apart from the page of the same name in the sidebar.
Finder _row(String name) =>
    find.descendant(of: find.byType(CalendarRows), matching: find.widgetWithText(Pressable, name));

// An entry of the open menu, apart from the pages and rows behind it.
Finder _entry(String label) => find.descendant(of: find.byType(PopIn), matching: find.text(label));

Future<void> _tapOptions(WidgetTester tester, String calendar) async {
  await tester.tap(find.bySemanticsLabel('Calendar options for $calendar'));
  await tester.pumpAndSettle();
}

// The text field of the open dialog, apart from the sidebar's search box behind it.
final _dialogField = find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField));

// New event's calendar button, which reads the calendar the event goes in.
Finder _into(String calendar) => find.widgetWithText(LabelButton, calendar);

CalendarList _list(WidgetTester tester) => shellWorkspace(tester).calendar.list;

// WCAG's contrast ratio of two opaque colours.
double _contrast(Color a, Color b) {
  final (x, y) = (a.computeLuminance(), b.computeLuminance());
  return (math.max(x, y) + 0.05) / (math.min(x, y) + 0.05);
}

void main() {
  group('the swatches', () {
    for (final (name, palette) in [('light', Palette.light), ('dark', Palette.dark)]) {
      test('every $name bar reads at 3:1 on the page, and the text at 4.5:1 on its tint', () {
        for (final colour in [...CalendarColours.names, CalendarColours.stone]) {
          final tone = palette.calendarTone(colour);
          expect(_contrast(tone.bar, palette.page), greaterThanOrEqualTo(3), reason: colour);
          final tint = Color.alphaBlend(tone.tint, palette.page);
          expect(_contrast(palette.text, tint), greaterThanOrEqualTo(4.5), reason: colour);
          expect(_contrast(palette.muted, tint), greaterThanOrEqualTo(4.5), reason: colour);
        }
      });
    }

    test('an unknown or missing colour is stone', () {
      expect(Palette.light.calendarTone('mauve'), Palette.light.calendarTone('stone'));
      expect(Palette.dark.calendarTone(null), Palette.dark.calendarTone('stone'));
    });

    test('the eight names are distinct and stone is none of them', () {
      expect(CalendarColours.names.toSet(), hasLength(8));
      expect(CalendarColours.names, isNot(contains(CalendarColours.stone)));
      expect({
        for (final name in CalendarColours.names) Palette.light.calendarTone(name).bar,
      }, hasLength(8));
    });
  });

  group('the calendar list', () {
    test('an event shows unless its calendar is hidden, My events included', () {
      final list = CalendarList(FakeBackend(), MemoryDeviceStore())..load('/vault');
      final events = [
        _event('a'),
        _event('b', calendar: 'Family.md'),
        _event('c', calendar: 'Work.md'),
      ];

      expect(list.shown(events), events);
      list.toggle('Family.md');
      expect([for (final e in list.shown(events)) e.path], ['a', 'c']);
      list.toggle(CalendarList.myEvents);
      expect([for (final e in list.shown(events)) e.path], ['c']);
      list.toggle('Family.md');
      expect([for (final e in list.shown(events)) e.path], ['b', 'c']);
    });

    test('one calendar on its own shows all of it, hidden or not, and nothing else', () {
      final list = CalendarList(FakeBackend(), MemoryDeviceStore())..load('/vault');
      final events = [
        _event('a'),
        _event('b', calendar: 'Family.md'),
        _event('c', calendar: 'Work.md'),
      ];
      list.toggle('Family.md');

      expect([for (final e in list.shown(events, only: 'Family.md')) e.path], ['b']);
      expect([for (final e in list.shown(events, only: CalendarList.myEvents)) e.path], ['a']);
    });

    test('hidden calendars are kept per vault on the device', () {
      final store = MemoryDeviceStore();
      final list = CalendarList(FakeBackend(), store)..load('/one');
      list.toggle('Family.md');

      final again = CalendarList(FakeBackend(), store)..load('/one');
      final other = CalendarList(FakeBackend(), store)..load('/two');

      expect(again.hidden.value, {'Family.md'});
      expect(other.hidden.value, isEmpty);
      expect(list.shownRev, 2);
    });

    test('hidden calendars follow a move', () {
      final list = CalendarList(FakeBackend(), MemoryDeviceStore())..load('/vault');
      list
        ..toggle('Family.md')
        ..toggle(CalendarList.myEvents);

      list.followMoves(const [MovedPage(from: 'Family.md', to: 'Home.md')]);

      expect(list.hidden.value, {'Home.md', CalendarList.myEvents});
    });

    test('an event goes in the last calendar used, if it can still be added to', () async {
      final backend = _calendars();
      final list = CalendarList(backend, MemoryDeviceStore())..load('/vault');
      await list.refresh();
      expect(list.lastUsed, CalendarList.myEvents);

      list.used('Work.md');
      expect(list.lastUsed, 'Work.md');
      // Its level drops to view-only, or it goes.
      backend.calendarAccess['Work.md'] = (false, CalendarLevel.view);
      await list.refresh();
      expect(list.lastUsed, CalendarList.myEvents);
    });

    test('calendars the user can only view or comment on are not offered for new events', () async {
      final backend = _calendars()..calendarAccess['Work.md'] = (true, CalendarLevel.comment);
      final list = CalendarList(backend, MemoryDeviceStore())..load('/vault');
      await list.refresh();

      expect([for (final each in list.writable) each.path], ['Family.md', 'server:Band.md']);
    });

    test('a colour shows at once and goes back, throwing, when the write fails', () async {
      final backend = _calendars();
      final list = CalendarList(backend, MemoryDeviceStore())..load('/vault');
      await list.refresh();
      final family = list.infoOf('Family.md')!;

      final write = list.setColour(family, 'red');
      expect(list.infoOf('Family.md')!.color, 'red');
      await write;
      expect(backend.properties['Family.md']!['color'], 'red');

      backend.failEdit = 'The page changed elsewhere.';
      await expectLater(list.setColour(list.infoOf('Family.md')!, 'green'), throwsA(anything));
      expect(list.infoOf('Family.md')!.color, 'red');
    });

    test('a calendar tab is its own, and is kept with its name', () {
      const family = CalendarTarget(only: 'Family.md', name: 'Family');
      expect(const CalendarTarget().sharesTab(family), isFalse);
      expect(family.sharesTab(const CalendarTarget(only: 'Family.md', name: 'Home')), isTrue);

      final tabs = TabsState()..open(family);
      final kept = TabsState()..restore(tabs.snapshot(), (_) => true);

      expect(kept.current.value, family);
    });
  });

  testWidgets('the list names My events and each side’s calendars', (tester) async {
    await pumpShell(tester, backend: _calendars());
    await _openCalendar(tester);

    expect(find.byType(CalendarListPanel), findsOneWidget);
    for (final name in ['My events', 'Family', 'Work', 'Band', 'Choir']) {
      expect(_row(name), findsOneWidget, reason: name);
    }
    // Synced first, as the sidebar has it, with its calendars under it, then This device's.
    double top(String name) => tester.getTopLeft(_row(name)).dy;
    final rows = find.byType(CalendarRows);
    final synced = tester.getTopLeft(find.descendant(of: rows, matching: find.text('Synced'))).dy;
    final device = tester
        .getTopLeft(find.descendant(of: rows, matching: find.text('This device')))
        .dy;
    expect(top('My events'), lessThan(synced));
    expect(top('Band'), greaterThan(synced));
    expect(top('Choir'), lessThan(device));
    expect(top('Family'), greaterThan(device));
    expect(find.byIcon(Icons.group_outlined), findsNWidgets(2));
  });

  testWidgets('events carry their calendar’s colour as a bar and a tint', (tester) async {
    await pumpShell(tester, backend: _calendars());
    await _openCalendar(tester);
    final tone = Palette.light.calendarTone('teal');

    final chip = find.ancestor(of: find.text('19:00 Dinner'), matching: find.byType(EventChip));
    final bar = find.descendant(
      of: chip,
      matching: find.byWidgetPredicate(
        (widget) => widget is ColoredBox && widget.color == tone.bar,
      ),
    );
    expect(bar, findsOneWidget);
    final fill = find.descendant(
      of: chip,
      matching: find.byWidgetPredicate(
        (widget) =>
            widget is Container &&
            widget.decoration is BoxDecoration &&
            (widget.decoration! as BoxDecoration).color == tone.tint,
      ),
    );
    expect(fill, findsOneWidget);
    // A page outside any calendar is stone.
    final stone = Palette.light.calendarTone('stone').bar;
    final journal = find.ancestor(of: find.text('08:00 Journal'), matching: find.byType(EventChip));
    expect(
      find.descendant(
        of: journal,
        matching: find.byWidgetPredicate((widget) => widget is ColoredBox && widget.color == stone),
      ),
      findsOneWidget,
    );
  });

  testWidgets('a chip says its calendar to a screen reader', (tester) async {
    final semantics = tester.ensureSemantics();
    await pumpShell(tester, backend: _calendars());
    await _openCalendar(tester);

    final dinner = tester.getSemantics(find.bySemanticsLabel(RegExp('^19:00 Dinner, ')));
    final journal = tester.getSemantics(find.bySemanticsLabel(RegExp('^08:00 Journal, ')));

    expect(dinner.label, contains(', Family'));
    // A page in no calendar names none: its label is the same but for that.
    expect(journal.label.split(', ').length, dinner.label.split(', ').length - 1);
    semantics.dispose();
  });

  testWidgets('unticking a calendar fades its events out, and ticking brings them back', (
    tester,
  ) async {
    await pumpShell(tester, backend: _calendars());
    await _openCalendar(tester);
    expect(find.text('19:00 Dinner'), findsOneWidget);

    await tester.tap(_row('Family'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 60));
    // Mid-fade: still drawn, not gone in one frame.
    expect(find.text('19:00 Dinner'), findsOneWidget);
    await tester.pumpAndSettle();

    expect(find.text('19:00 Dinner'), findsNothing);
    expect(find.text('09:00 Standup'), findsOneWidget);
    expect(_list(tester).hidden.value, {'Family.md'});

    await tester.tap(_row('Family'));
    await tester.pumpAndSettle();
    expect(find.text('19:00 Dinner'), findsOneWidget);
    expect(_list(tester).hidden.value, isEmpty);
  });

  testWidgets('My events can be hidden too, and nothing else goes with it', (tester) async {
    await pumpShell(tester, backend: _calendars());
    await _openCalendar(tester);

    await tester.tap(_row('My events'));
    await tester.pumpAndSettle();

    expect(find.text('08:00 Journal'), findsNothing);
    expect(find.text('19:00 Dinner'), findsOneWidget);
  });

  testWidgets('hiding is the device’s: no page changes and the choice is kept', (tester) async {
    final backend = _calendars();
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);

    await tester.tap(_row('Work'));
    await tester.pumpAndSettle();

    expect(backend.propertyEdits, isEmpty);
    expect(backend.properties['Work.md'], {'calendar': true, 'color': 'blue'});
    expect(backend.device.read('calendars-hidden:/vault'), ['Work.md']);
  });

  testWidgets('a check shows its state to a screen reader and is a Tab stop', (tester) async {
    final semantics = tester.ensureSemantics();
    await pumpShell(tester, backend: _calendars());
    await _openCalendar(tester);
    final row = _row('Family');

    var data = tester.getSemantics(row).getSemanticsData();
    expect(data.flagsCollection.isChecked, CheckedState.isTrue);
    expect(data.hasAction(SemanticsAction.focus), isTrue);
    await tester.tap(row);
    await tester.pumpAndSettle();
    data = tester.getSemantics(row).getSemanticsData();
    expect(data.flagsCollection.isChecked, CheckedState.isFalse);
    semantics.dispose();
  });

  testWidgets('New calendar makes a page with the name, colour and side chosen', (tester) async {
    final backend = _calendars();
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);

    await tester.tap(find.text('New calendar'));
    await tester.pumpAndSettle();
    await tester.enterText(_dialogField, 'Holiday');
    await tester.tap(find.bySemanticsLabel('Orange'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Make calendar'));
    await tester.pumpAndSettle();

    // The first side is Server, which the dialog starts at.
    expect(backend.properties['server:Holiday.md'], {'calendar': true, 'color': 'orange'});
    expect(_row('Holiday'), findsOneWidget);
    expect(find.text('Made the calendar Holiday.'), findsOneWidget);
  });

  testWidgets('New calendar can live on another side, and asks for a name', (tester) async {
    final backend = _calendars();
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);

    await tester.tap(find.text('New calendar'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Make calendar'));
    await tester.pumpAndSettle();
    expect(find.text('Give the calendar a name.'), findsOneWidget);

    await tester.enterText(_dialogField, 'Gym');
    await tester.tap(find.widgetWithText(LabelButton, 'Synced'));
    await tester.pumpAndSettle();
    await tester.tap(_entry('This device'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Make calendar'));
    await tester.pumpAndSettle();

    expect(backend.properties['Gym.md']!['calendar'], isTrue);
  });

  testWidgets('Colour changes the calendar’s swatch and its events at once', (tester) async {
    final backend = _calendars();
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);

    await _tapOptions(tester, 'Family');
    await tester.tap(_entry('Colour'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Red'));
    await tester.pumpAndSettle();

    expect(backend.properties['Family.md']!['color'], 'red');
    final bar = Palette.light.calendarTone('red').bar;
    final chip = find.ancestor(of: find.text('19:00 Dinner'), matching: find.byType(EventChip));
    expect(
      find.descendant(
        of: chip,
        matching: find.byWidgetPredicate((widget) => widget is ColoredBox && widget.color == bar),
      ),
      findsOneWidget,
    );
  });

  testWidgets('a colour the write refuses goes back and says why', (tester) async {
    final backend = _calendars();
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);
    backend.failEdit = 'The page changed elsewhere.';

    await _tapOptions(tester, 'Family');
    await tester.tap(_entry('Colour'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Red'));
    await tester.pumpAndSettle();

    expect(_list(tester).infoOf('Family.md')!.color, 'teal');
    expect(find.textContaining('The page changed elsewhere.'), findsOneWidget);
  });

  testWidgets('New event offers the calendars it can add to, starting at the last used', (
    tester,
  ) async {
    final backend = _calendars();
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);

    await tester.tap(find.text('New event').first);
    await tester.pumpAndSettle();
    await tester.tap(_into('My events'));
    await tester.pumpAndSettle();
    expect(_entry('Family'), findsOneWidget);
    expect(_entry('Work'), findsOneWidget);
    expect(_entry('Band'), findsOneWidget);
    // Choir is view-only, so it is left out.
    expect(_entry('Choir'), findsNothing);
    await tester.tap(_entry('Family'));
    await tester.pumpAndSettle();
    await tester.enterText(_dialogField, 'Lunch');
    await tester.tap(find.text('Make event'));
    await tester.pumpAndSettle();

    expect(backend.properties.keys, contains('Family/Lunch.md'));
    expect(_list(tester).lastUsed, 'Family.md');

    await tester.tap(find.text('New event').first);
    await tester.pumpAndSettle();
    expect(_into('Family'), findsOneWidget);
  });

  testWidgets('with nothing but My events to choose, New event has no calendar picker', (
    tester,
  ) async {
    await pumpShell(tester, backend: FakeBackend());
    await _openCalendar(tester);

    await tester.tap(find.text('New event').first);
    await tester.pumpAndSettle();

    expect(
      find.descendant(of: find.byType(PanelCard), matching: find.text('Calendar')),
      findsNothing,
    );
    expect(_into('My events'), findsNothing);
  });

  testWidgets('an event made in a Server calendar goes in its side, under it', (tester) async {
    final backend = _calendars();
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);

    await tester.tap(find.text('New event').first);
    await tester.pumpAndSettle();
    await tester.tap(_into('My events'));
    await tester.pumpAndSettle();
    await tester.tap(_entry('Band'));
    await tester.pumpAndSettle();
    await tester.enterText(_dialogField, 'Soundcheck');
    await tester.tap(find.text('Make event'));
    await tester.pumpAndSettle();

    expect(backend.properties.keys, contains('server:Band/Soundcheck.md'));
  });

  testWidgets('an event made in a hidden calendar turns it back on, so it can be seen', (
    tester,
  ) async {
    final backend = _calendars();
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);
    await tester.tap(_row('Work'));
    await tester.pumpAndSettle();
    expect(_list(tester).hidden.value, {'Work.md'});

    await tester.tap(find.text('New event').first);
    await tester.pumpAndSettle();
    await tester.tap(_into('My events'));
    await tester.pumpAndSettle();
    await tester.tap(_entry('Work'));
    await tester.pumpAndSettle();
    await tester.enterText(_dialogField, 'Review');
    await tester.tap(find.text('Make event'));
    await tester.pumpAndSettle();

    expect(_list(tester).hidden.value, isEmpty);
  });

  testWidgets('Open on its own shows one calendar in a tab named for it, with no list', (
    tester,
  ) async {
    await pumpShell(tester, backend: _calendars());
    await _openCalendar(tester);

    await _tapOptions(tester, 'Family');
    await tester.tap(_entry('Open on its own'));
    await tester.pumpAndSettle();

    final target = shellWorkspace(tester).tabs.current.value;
    expect(target, const CalendarTarget(only: 'Family.md', name: 'Family'));
    expect(find.text('19:00 Dinner'), findsOneWidget);
    expect(find.text('09:00 Standup'), findsNothing);
    expect(find.text('08:00 Journal'), findsNothing);
    expect(find.byType(CalendarListPanel), findsNothing);
    // The plain Calendar is still its own tab.
    expect(shellWorkspace(tester).tabs.tabs.value.length, 3);
  });

  testWidgets('a calendar alone ignores what is hidden and starts New event in it', (tester) async {
    final backend = _calendars();
    await pumpShell(tester, backend: backend);
    await _openCalendar(tester);
    await tester.tap(_row('Family'));
    await tester.pumpAndSettle();

    shellWorkspace(tester).openCalendarOnly('Family.md');
    await tester.pumpAndSettle();
    expect(find.text('19:00 Dinner'), findsOneWidget);

    // Nothing to choose from here: New event starts in the calendar alone.
    await tester.tap(find.text('New event').first);
    await tester.pumpAndSettle();
    expect(_into('Family'), findsOneWidget);
  });

  testWidgets('a calendar page opens as its calendar from its header and its menu', (tester) async {
    await pumpShell(tester, backend: _calendars());
    await shellWorkspace(tester).openPage('Family.md', 'Family');
    await tester.pumpAndSettle();

    await tester.tap(find.text('Open as calendar'));
    await tester.pumpAndSettle();
    expect(
      shellWorkspace(tester).tabs.current.value,
      const CalendarTarget(only: 'Family.md', name: 'Family'),
    );

    await shellWorkspace(tester).openPage('Work.md', 'Work');
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    await tester.tap(_entry('Open as calendar'));
    await tester.pumpAndSettle();
    expect(
      shellWorkspace(tester).tabs.current.value,
      const CalendarTarget(only: 'Work.md', name: 'Work'),
    );
  });

  testWidgets('an ordinary page has no Open as calendar', (tester) async {
    await pumpShell(tester, backend: _calendars());
    await shellWorkspace(tester).openPage('Journal.md', 'Journal');
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();

    expect(find.text('Open as calendar'), findsNothing);
    expect(find.text('Layout'), findsOneWidget);
  });

  testWidgets('Share on a calendar page starts the level at Can edit', (tester) async {
    await pumpShell(tester, backend: _calendars());
    await _openCalendar(tester);

    await _tapOptions(tester, 'Band');
    await tester.tap(_entry('Share…'));
    await tester.pumpAndSettle();

    expect(find.byType(ShareDialog), findsOneWidget);
    expect(
      find.descendant(of: find.byType(ShareDialog), matching: find.text('Can edit')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: find.byType(ShareDialog), matching: find.text('Can view')),
      findsNothing,
    );
  });

  testWidgets('Share on any other page still starts at Can view', (tester) async {
    await pumpShell(tester, backend: _calendars());
    await tester.tap(find.text('Team notes'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Share…'));
    await tester.pumpAndSettle();

    expect(
      find.descendant(of: find.byType(ShareDialog), matching: find.text('Can view')),
      findsOneWidget,
    );
  });

  testWidgets('a Local calendar says it can’t be shared until it is on Server', (tester) async {
    await pumpShell(tester, backend: _calendars());
    await _openCalendar(tester);

    await _tapOptions(tester, 'Family');

    expect(_entry('It can’t be shared until it’s moved to Server.'), findsOneWidget);
    await tester.tap(_entry('Share…'));
    await tester.pumpAndSettle();
    expect(find.byType(ShareDialog), findsNothing);
  });

  testWidgets('a calendar you only view can’t be coloured or renamed', (tester) async {
    await pumpShell(tester, backend: _calendars());
    await _openCalendar(tester);

    await _tapOptions(tester, 'Choir');
    await tester.tap(_entry('Colour'));
    await tester.pumpAndSettle();

    expect(find.bySemanticsLabel('Colour of Choir'), findsNothing);
    expect(find.byType(SwatchRow), findsNothing);
  });

  testWidgets('Activity opens the calendar\'s activity panel', (tester) async {
    await pumpShell(tester, backend: _calendars());
    await _openCalendar(tester);

    await _tapOptions(tester, 'Band');
    await tester.tap(_entry('Activity'));
    await tester.pumpAndSettle();

    expect(find.text('Activity in Band'), findsOneWidget);
  });

  group('on an Android phone', () {
    testWidgets('the list opens as a sheet from the toolbar, with 48 px rows', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.android;
      try {
        await pumpShell(tester, backend: _calendars(), size: const Size(390, 844));
        shellWorkspace(tester).openCalendar();
        await tester.pumpAndSettle();
        expect(find.byType(CalendarListPanel), findsNothing);

        await tester.tap(find.text('Calendars'));
        await tester.pumpAndSettle();

        for (final name in ['My events', 'Family', 'Band']) {
          expect(tester.getSize(_row(name)).height, greaterThanOrEqualTo(48), reason: name);
        }
        await tester.tap(_row('Family'));
        await tester.pumpAndSettle();
        expect(_list(tester).hidden.value, {'Family.md'});
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });
  });
}
