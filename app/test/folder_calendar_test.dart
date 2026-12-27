// A page's sub-pages on a calendar: where each sits, how it spans days, dragging and adding by
// day, the "No date" tray, a read-only page, and the layout kept in the saved view.
import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/folder/folder_rows.dart';
import 'package:cortexmd/src/folder/property_types.dart';
import 'package:cortexmd/src/folder/saved_views.dart';
import 'package:cortexmd/src/rust/api/saved_views.dart';
import 'package:cortexmd/src/rust/api/views.dart';
import 'package:cortexmd/src/state/folder_calendar.dart';
import 'package:cortexmd/src/state/folder_state.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/ui/calendar/day_cell.dart';
import 'package:cortexmd/src/ui/calendar/event_chip.dart';
import 'package:cortexmd/src/ui/folder/folder_calendar.dart';
import 'package:cortexmd/src/ui/kit/held_draggable.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart' show kLongPressTimeout;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

FolderRow _row(String title, Map<String, Object?> properties) =>
    FolderRow(path: '$title.md', title: title, rev: 'r', properties: properties);

// Projects' Native app on the 10th to the 12th of this month, and Editor spike with no day.
final _month = todayDay().substring(0, 8);
String _day(int number) => '$_month${number.toString().padLeft(2, '0')}';

FakeBackend _plan() => FakeBackend()
  ..properties['Projects/Native app.md'] = {'date': _day(10), 'end': _day(12)}
  ..properties['Projects/Editor spike.md'] = {'status': 'backlog'};

// The calendar over Projects' sub-pages, on fixed days.
Future<(FakeBackend, FolderCalendar)> _calendar({bool editable = true}) async {
  final backend = _plan();
  final folder = FolderState(backend, 'Projects.md', layout: PageMode.calendar);
  await folder.load();
  final calendar = FolderCalendar(backend, folder, editable: editable, today: () => '2026-12-08');
  addTearDown(() {
    calendar.dispose();
    folder.dispose();
  });
  return (backend, calendar);
}

Future<void> _openCalendar(WidgetTester tester) async {
  await tester.tap(find.text('Projects'));
  await tester.pumpAndSettle();
  shellWorkspace(tester).views.set('Projects.md', PageMode.calendar);
  await tester.pumpAndSettle();
}

// Opens Projects in a table, then the saved view `name` as a calendar from its menu.
Future<void> _showTableThenCalendar(WidgetTester tester, String name) async {
  await tester.tap(find.text('Projects'));
  await tester.pumpAndSettle();
  shellWorkspace(tester).views.set('Projects.md', PageMode.table);
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('More for the view $name'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Show as calendar'));
  await tester.pumpAndSettle();
  await tester.pump(saveDelay);
  await tester.pumpAndSettle();
}

Finder _cell(String day) => find.byWidgetPredicate((w) => w is DayCell && w.day == day);

Finder _chips(String day) => find.descendant(of: _cell(day), matching: find.byType(EventChip));

Finder _inCalendar(Finder finder) =>
    find.descendant(of: find.byType(FolderCalendarView), matching: finder);

// Drags what is at `from` to the middle of `to`, as a finger or the mouse would; held first,
// as a page under No date lifts on a long press on touch.
Future<void> _drag(WidgetTester tester, Offset from, Offset to) async {
  final gesture = await tester.startGesture(from);
  await tester.pump(kLongPressTimeout + const Duration(milliseconds: 50));
  await gesture.moveTo(Offset((from.dx + to.dx) / 2, (from.dy + to.dy) / 2));
  await gesture.moveTo(to);
  await gesture.up();
  await tester.pumpAndSettle();
}

void main() {
  group('date properties', () {
    test('a key is one when every page that has it holds a day, the date property first', () {
      final rows = [
        _row('A', {'due': '2026-12-01', 'date': '2026-12-02', 'end': '2026-12-03'}),
        _row('B', {'due': '2026-12-05', 'note': 'soon', 'time': '09:30'}),
      ];
      expect(dateKeys(rows), ['date', 'due']);
    });

    test('a key with one value that is no day is not one', () {
      final rows = [
        _row('A', {'due': '2026-12-01'}),
        _row('B', {'due': 'next week'}),
      ];
      expect(dateKeys(rows), ['date']);
    });

    test('with no day anywhere the date property is the only one', () {
      expect(
        dateKeys([
          _row('A', {}),
          _row('B', {'status': 'done'}),
        ]),
        ['date'],
      );
      expect(dateKeys(const []), ['date']);
    });

    test('the view’s choice holds while pages have days in it, else the first key', () {
      final rows = [
        _row('A', {'date': '2026-12-02', 'due': '2026-12-01'}),
      ];
      expect(dateKeyOf(rows, 'due'), 'due');
      expect(dateKeyOf(rows, null), 'date');
      expect(dateKeyOf(rows, 'status'), 'date');
    });

    test('the page’s own Date properties are offered before any page has them, others never', () {
      final defined = [
        definition('Deadline', PropertyType.date),
        definition('Code', PropertyType.text),
      ];
      final rows = [
        _row('A', {'Code': '2026-12-01'}),
      ];
      expect(dateKeys(rows, defined), ['date', 'Deadline']);
      expect(dateKeyOf(rows, 'Deadline', defined), 'Deadline');
      expect(dateKeyOf(rows, 'Code', defined), 'date');
    });

    test('a valued Date property of the page places pages ahead of the date fallback', () {
      final defined = [definition('Deadline', PropertyType.date)];
      final rows = [
        _row('A', {'Deadline': '2026-12-01'}),
        _row('B', {'Deadline': 'later'}),
      ];
      expect(dateKeys(rows, defined), ['Deadline']);
      expect(dateKeyOf(rows, null, defined), 'Deadline');
    });

    test('a board keeps its grouping through the calendar, which keeps its date', () {
      final board = newView('Board', PageMode.kanban).copyWith(group: () => 'Stage');
      expect(board.withLayout('list').withLayout('kanban').group, 'Stage');
      final calendar = board.withLayout('calendar').copyWith(date: () => 'Deadline');
      final back = calendar.withLayout('kanban');
      expect((back.group, back.date), ('Stage', 'Deadline'));
      expect(back.withLayout('calendar').date, 'Deadline');
    });
  });

  group('calendar of sub-pages', () {
    test('a page sits on its day, spans to its End date, and one with no day waits', () async {
      final (_, calendar) = await _calendar();
      final events = calendar.data.value.events;

      expect(events, hasLength(1));
      expect(
        (events.single.title, events.single.date, events.single.end),
        ('Native app', _day(10), _day(12)),
      );
      expect([for (final row in calendar.noDate.value) row.title], ['Editor spike']);
    });

    test('an End date before the start, or no valid time, leaves a one-day page', () async {
      final backend = FakeBackend()
        ..properties['Projects/Native app.md'] = {
          'date': '2026-12-10',
          'end': '2026-12-09',
          'time': '25:00',
        };
      final folder = FolderState(backend, 'Projects.md', layout: PageMode.calendar);
      await folder.load();
      final calendar = FolderCalendar(backend, folder, editable: true);
      addTearDown(() {
        calendar.dispose();
        folder.dispose();
      });

      final event = calendar.data.value.events.single;
      expect(event.end, '2026-12-10');
      expect(event.time, isNull);
    });

    test('a one-digit hour reads, padded, and the page keeps it as typed', () async {
      final backend = FakeBackend()
        ..properties['Projects/Native app.md'] = {
          'date': '2026-12-10',
          'time': '9:30',
          'end_time': '10:15',
        };
      final folder = FolderState(backend, 'Projects.md', layout: PageMode.calendar);
      await folder.load();
      final calendar = FolderCalendar(backend, folder, editable: true);
      addTearDown(() {
        calendar.dispose();
        folder.dispose();
      });

      final event = calendar.data.value.events.single;
      expect((event.time, event.endTime), ('09:30', '10:15'));
      expect(backend.properties['Projects/Native app.md']!['time'], '9:30');
    });

    test('moving a spanning page keeps its length, in one write', () async {
      final (backend, calendar) = await _calendar();

      await calendar.moveEvent(calendar.data.value.events.single, _day(20));

      expect(backend.properties['Projects/Native app.md'], {'date': _day(20), 'end': _day(22)});
      expect(backend.propertyEdits, hasLength(1));
      // Shown at once, and again once the pages are read back.
      expect(calendar.data.value.events.single.date, _day(20));
    });

    test('moving a one-day page writes its date alone and keeps its time', () async {
      final backend = FakeBackend()
        ..properties['Projects/Native app.md'] = {'date': '2026-12-10', 'time': '09:30'};
      final folder = FolderState(backend, 'Projects.md', layout: PageMode.calendar);
      await folder.load();
      final calendar = FolderCalendar(backend, folder, editable: true);
      addTearDown(() {
        calendar.dispose();
        folder.dispose();
      });

      await calendar.moveEvent(calendar.data.value.events.single, '2026-12-11');

      expect(backend.properties['Projects/Native app.md'], {'date': '2026-12-11', 'time': '09:30'});
      expect([for (final edit in backend.propertyEdits.single.$2) edit.key], ['date']);
    });

    test('pages sit on the page’s own Date property and new ones start on it', () async {
      final backend = FakeBackend()
        ..properties['Projects/Native app.md'] = {'Deadline': '2026-12-01'}
        ..propertyDefs['Projects.md'] = [definition('Deadline', PropertyType.date)];
      final folder = FolderState(backend, 'Projects.md', layout: PageMode.calendar);
      await folder.load();
      final calendar = FolderCalendar(backend, folder, editable: true);
      addTearDown(() {
        calendar.dispose();
        folder.dispose();
      });

      expect(calendar.data.value.events.single.date, '2026-12-01');
      expect([for (final row in calendar.noDate.value) row.title], ['Editor spike']);
      expect(calendar.startingOn('2026-12-05'), {'Deadline': '2026-12-05'});
    });

    test('a page with no day takes the one it is dropped on', () async {
      final (backend, calendar) = await _calendar();
      final waiting = calendar.noDate.value.single;

      await calendar.moveEvent(calendar.undated(waiting), _day(18));

      expect(backend.properties['Projects/Editor spike.md'], {
        'status': 'backlog',
        'date': _day(18),
      });
      expect(calendar.noDate.value, isEmpty);
      expect([
        for (final event in calendar.data.value.events) event.title,
      ], containsAll(['Native app', 'Editor spike']));
    });

    test('a page that can’t be changed doesn’t move', () async {
      final (backend, calendar) = await _calendar(editable: false);

      await calendar.moveEvent(calendar.data.value.events.single, _day(20));

      expect(backend.propertyEdits, isEmpty);
      expect(calendar.canEdit, isFalse);
    });

    test('a move the write refuses goes back, saying which page', () async {
      final (backend, calendar) = await _calendar();
      backend.failEdit = 'The page is locked.';

      await calendar.moveEvent(calendar.data.value.events.single, _day(20));

      expect(calendar.data.value.events.single.date, _day(10));
      expect(calendar.folder.failure.value, startsWith('Couldn’t change Date of “Native app”.'));
    });

    test('a new page starts on its day, with the time only for the date property', () async {
      final (_, calendar) = await _calendar();
      expect(calendar.startingOn(_day(15)), {'date': _day(15)});
      expect(calendar.startingOn(_day(15), time: '13:30'), {'date': _day(15), 'time': '13:30'});
    });
  });

  group('the calendar layout', () {
    testWidgets('pages sit on their days, and one with no day shows under No date', (tester) async {
      await pumpShell(tester, backend: _plan());
      await _openCalendar(tester);

      for (final day in [10, 11, 12]) {
        expect(_chips(_day(day)), findsOneWidget);
      }
      expect(_chips(_day(13)), findsNothing);
      expect(find.text('No date · 1'), findsOneWidget);
      expect(_inCalendar(find.text('Editor spike')), findsOneWidget);
      expect(_inCalendar(find.text('Native app')), findsNWidgets(3));
    });

    testWidgets('a page dragged to another day takes that date and keeps its length', (
      tester,
    ) async {
      final backend = await pumpShell(tester, backend: _plan());
      await _openCalendar(tester);

      await _drag(tester, tester.getCenter(_chips(_day(10))), tester.getCenter(_cell(_day(20))));

      expect(backend.properties['Projects/Native app.md'], {'date': _day(20), 'end': _day(22)});
      expect(_chips(_day(10)), findsNothing);
      expect(_chips(_day(22)), findsOneWidget);
    });

    testWidgets('a page from No date dragged onto a day is placed there', (tester) async {
      final backend = await pumpShell(tester, backend: _plan());
      await _openCalendar(tester);

      await _drag(
        tester,
        tester.getCenter(_inCalendar(find.text('Editor spike'))),
        tester.getCenter(_cell(_day(18))),
      );

      expect(backend.properties['Projects/Editor spike.md']!['date'], _day(18));
      expect(_chips(_day(18)), findsOneWidget);
      expect(find.textContaining('No date'), findsNothing);
    });

    testWidgets('the Menu key on a page under No date offers Open and Put on the day', (
      tester,
    ) async {
      final backend = await pumpShell(tester, backend: _plan());
      await _openCalendar(tester);
      final chip = _inCalendar(find.text('Editor spike'));
      Focus.of(tester.element(chip)).requestFocus();
      await tester.pump();

      await tester.sendKeyEvent(LogicalKeyboardKey.contextMenu);
      await tester.pumpAndSettle();
      expect(find.text('Open'), findsOneWidget);
      await tester.tap(find.textContaining('Put on '));
      await tester.pumpAndSettle();

      expect(backend.properties['Projects/Editor spike.md']!['date'], todayDay());
    });

    testWidgets('a + on a day adds a sub-page that starts on it', (tester) async {
      final semantics = tester.ensureSemantics();
      final backend = await pumpShell(tester, backend: _plan());
      await _openCalendar(tester);

      await tester.tapAt(tester.getCenter(_cell(_day(20))));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(
          of: _cell(_day(20)),
          matching: find.bySemanticsLabel(RegExp('^New page on ')),
        ),
      );
      await tester.pumpAndSettle();

      expect(backend.created, 1);
      expect(backend.properties['Projects/Untitled 1.md'], {'date': _day(20)});
      expect(shellWorkspace(tester).tabs.currentPath.value, 'Projects/Untitled 1.md');
      semantics.dispose();
    });

    testWidgets('a double-click on a day adds a sub-page that starts on it', (tester) async {
      final backend = await pumpShell(tester, backend: _plan());
      await _openCalendar(tester);
      final at = tester.getCenter(_cell(_day(21)));

      await tester.tapAt(at);
      await tester.pump(const Duration(milliseconds: 100));
      await tester.tapAt(at);
      await tester.pumpAndSettle();

      expect(backend.properties['Projects/Untitled 1.md'], {'date': _day(21)});
    });

    testWidgets('New page adds on the day the cursor is on', (tester) async {
      final backend = await pumpShell(tester, backend: _plan());
      await _openCalendar(tester);

      await tester.tapAt(tester.getCenter(_cell(_day(19))));
      await tester.pump(const Duration(milliseconds: 400));
      await tester.tap(_inCalendar(find.text('New page')));
      await tester.pumpAndSettle();

      expect(backend.properties['Projects/Untitled 1.md'], {'date': _day(19)});
    });

    testWidgets('a read-only page shows its pages but can’t move or add them', (tester) async {
      final semantics = tester.ensureSemantics();
      final backend = _plan();
      await pumpShell(tester, backend: backend);
      shellWorkspace(tester).vaultReadOnly.value = true;
      await _openCalendar(tester);

      expect(_chips(_day(10)), findsOneWidget);
      expect(find.byType(HeldDraggable<CalendarEvent>), findsNothing);
      expect(_inCalendar(find.text('New page')), findsNothing);
      await tester.tapAt(tester.getCenter(_cell(_day(20))));
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel(RegExp('^New page on ')), findsNothing);
      expect(backend.created, 0);
      semantics.dispose();
    });

    testWidgets('on an Android phone the page fits, and a page under No date keeps 48 px', (
      tester,
    ) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.android;
      try {
        await pumpShell(tester, backend: _plan(), size: const Size(390, 844));
        await shellWorkspace(tester).openPage('Projects.md', 'Projects');
        shellWorkspace(tester).views.set('Projects.md', PageMode.calendar);
        await tester.pumpAndSettle();

        expect(tester.takeException(), isNull);
        final chip = find.ancestor(
          of: _inCalendar(find.text('Editor spike')),
          matching: find.byType(Pressable),
        );
        expect(tester.getSize(chip.first).height, greaterThanOrEqualTo(48));
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });

    testWidgets('Place by offers the date properties the pages have, and keeps the choice', (
      tester,
    ) async {
      final backend = _plan()
        ..properties['Projects/Editor spike.md'] = {'due': _day(18)}
        ..savedViews['Projects.md'] = [
          const SavedFolderView(name: 'All', layout: 'table', filters: [], sorts: []),
        ];
      await pumpShell(tester, backend: backend);
      await _showTableThenCalendar(tester, 'All');

      // Native app has the date, Editor spike only a due day, so it waits.
      expect(shellWorkspace(tester).views.of('Projects.md').value, PageMode.calendar);
      expect(_chips(_day(10)), findsOneWidget);
      expect(_chips(_day(18)), findsNothing);

      await tester.tap(find.text('Place by Date'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Due'));
      await tester.pumpAndSettle();
      expect(_chips(_day(18)), findsOneWidget);
      expect(_chips(_day(10)), findsNothing);
      expect(find.text('No due · 1'), findsOneWidget);

      await tester.pump(saveDelay);
      await tester.pumpAndSettle();
      final (_, views) = backend.viewSaves.last;
      expect((views.single.layout, views.single.date), ('calendar', 'due'));
    });

    testWidgets('a board shown as a calendar and back keeps its grouping, saved', (tester) async {
      final backend = _plan()
        ..savedViews['Projects.md'] = [
          const SavedFolderView(
            name: 'Board',
            layout: 'kanban',
            filters: [],
            sorts: [],
            group: 'status',
          ),
        ];
      await pumpShell(tester, backend: backend);
      await tester.tap(find.text('Projects'));
      await tester.pumpAndSettle();
      shellWorkspace(tester).views.set('Projects.md', PageMode.kanban);
      await tester.pumpAndSettle();
      for (final layout in ['calendar', 'kanban']) {
        await tester.tap(find.bySemanticsLabel('More for the view Board'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Show as $layout'));
        await tester.pumpAndSettle();
        await tester.pump(saveDelay);
        await tester.pumpAndSettle();
      }

      final (_, views) = backend.viewSaves.last;
      expect((views.single.layout, views.single.group), ('kanban', 'status'));
    });

    testWidgets('on touch a swipe on the No date tray scrolls it rather than lifting a page', (
      tester,
    ) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.android;
      try {
        final backend = _plan();
        for (var n = 1; n <= 12; n++) {
          backend.pages['local']!['Projects/Waiting $n.md'] = 'Waiting $n';
        }
        await pumpShell(tester, backend: backend, size: const Size(390, 844));
        await shellWorkspace(tester).openPage('Projects.md', 'Projects');
        shellWorkspace(tester).views.set('Projects.md', PageMode.calendar);
        await tester.pumpAndSettle();
        final chip = _inCalendar(find.text('Editor spike'));
        final tray = find.ancestor(of: chip, matching: find.byType(Scrollable));
        final position = tester.state<ScrollableState>(tray.first).position;

        await tester.dragFrom(tester.getCenter(chip), const Offset(-150, 0));
        await tester.pumpAndSettle();

        expect(position.pixels, greaterThan(0));
        expect(backend.propertyEdits, isEmpty);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });

    testWidgets('a short window scrolls the folder view as one, not the calendar inside it', (
      tester,
    ) async {
      await pumpShell(tester, backend: _plan(), size: const Size(1000, 600));
      await shellWorkspace(tester).openPage('Projects.md', 'Projects');
      shellWorkspace(tester).views.set('Projects.md', PageMode.calendar);
      await tester.pumpAndSettle();
      final vertical = find.descendant(
        of: find.byType(FolderCalendarView),
        matching: find.byWidgetPredicate(
          (widget) => widget is SingleChildScrollView && widget.scrollDirection == Axis.vertical,
        ),
      );
      expect(vertical, findsNothing);
      expect(tester.getSize(find.byType(FolderCalendarView)).height, greaterThanOrEqualTo(600));
    });

    testWidgets('an older calendar keeps its date property, and leaving it keeps it apart', (
      tester,
    ) async {
      final backend = _plan()
        ..savedViews['Projects.md'] = [
          const SavedFolderView(name: 'Plan', layout: 'table', filters: [], sorts: []),
        ];
      await pumpShell(tester, backend: backend);
      await _showTableThenCalendar(tester, 'Plan');
      expect(backend.viewSaves.last.$2.single.layout, 'calendar');
      await tester.pumpWidget(const SizedBox());

      // The next launch reads the file, where the view also names its date property.
      final next = FakeBackend(device: backend.device)
        ..properties.addAll(backend.properties)
        ..savedViews['Projects.md'] = [
          for (final view in backend.savedViews['Projects.md']!) view.copyWith(date: () => 'date'),
        ];
      await pumpShell(tester, backend: next);
      await tester.tap(find.text('Projects').first);
      await tester.pumpAndSettle();
      expect(find.byType(FolderCalendarView), findsOneWidget);
      expect(_chips(_day(10)), findsOneWidget);

      await tester.tap(find.bySemanticsLabel('More for the view Plan'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Show as kanban'));
      await tester.pumpAndSettle();
      await tester.pump(saveDelay);
      await tester.pumpAndSettle();

      final (_, views) = next.viewSaves.last;
      expect(views.single.layout, 'kanban');
      expect((views.single.group, views.single.date), (null, 'date'));
    });
  });
}
