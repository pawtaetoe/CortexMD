// The event popover and a calendar's Activity (shared calendars, Phase E3).
import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/editor/widgets/threads_panel.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/rust/api/views.dart';
import 'package:cortexmd/src/ui/calendar/calendar_activity.dart';
import 'package:cortexmd/src/ui/calendar/calendar_view.dart';
import 'package:cortexmd/src/ui/calendar/event_popover.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/spaces/changes_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _calendar = 'server:Family.md';
const _dinner = 'server:Family/Dinner.md';

// Seconds since the epoch `ago` before now.
int _before(Duration ago) => DateTime.now().subtract(ago).millisecondsSinceEpoch ~/ 1000;

SpaceChange _change(String commit, String path, String name, int at) => SpaceChange(
  commit: commit,
  at: at,
  path: path,
  user: name.toLowerCase(),
  name: name,
  actor: 'user',
);

// A paired FakeBackend with the blue Server calendar Family holding Dinner today at 18:00.
FakeBackend _family() {
  final backend = FakeBackend(paired: true);
  backend.pages['server']!
    ..[_calendar] = 'Family'
    ..[_dinner] = 'Dinner';
  backend.properties
    ..[_calendar] = {'calendar': true, 'color': 'blue'}
    ..[_dinner] = {'date': todayDay(), 'time': '18:00'};
  return backend;
}

Future<void> _openDinner(WidgetTester tester) async {
  await tester.tap(find.text('Calendar'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('18:00 Dinner'));
  await tester.pumpAndSettle();
}

// The page-level thread with Jo's comment, and a passage thread the popover leaves out.
void _commented(FakeBackend backend) {
  backend
    ..reviews[_dinner] = 'review'
    ..threads['review'] = const [
      ReviewThread(
        id: 'c1',
        title: 'Page',
        comments: [ThreadComment(id: 'm1', writer: 'Jo', text: 'Bring chairs')],
        onPage: true,
      ),
      ReviewThread(
        id: 'c2',
        title: '“dessert”',
        comments: [ThreadComment(id: 'm2', writer: 'Mum', text: 'Which one?')],
        onPage: false,
      ),
    ];
}

void main() {
  testWidgets('an event shows when, its calendar, and who added and last changed it', (
    tester,
  ) async {
    final backend = _family()
      ..calendarActivity[_dinner] = [
        _change('c2', _dinner, 'Mum', _before(const Duration(hours: 2, minutes: 1))),
        _change('c1', 'server:Family/Dinner/Menu.md', 'Ann', _before(const Duration(hours: 3))),
        _change('c0', _dinner, 'Jo', _before(const Duration(days: 2))),
      ];
    await pumpShell(tester, backend: backend);
    await _openDinner(tester);

    expect(find.text('Family'), findsWidgets);
    expect(find.textContaining('18:00'), findsWidgets);
    // A sub-page's change is not the event's own.
    expect(find.text('Added by Jo · Changed by Mum, 2 hours ago'), findsOneWidget);
    expect(backend.calendarActivityReads, [(_dinner, null)]);

    await tester.tap(find.text('Open page'));
    await tester.pumpAndSettle();
    expect(find.text('Body of Dinner.'), findsOneWidget);
  });

  testWidgets('a Local event names no one and reads no activity', (tester) async {
    final backend = FakeBackend()..properties['Journal.md'] = {'date': todayDay()};
    await pumpShell(tester, backend: backend);
    await tester.tap(find.text('Calendar'));
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(of: find.byType(EventChip), matching: find.text('Journal')));
    await tester.pumpAndSettle();

    expect(
      find.descendant(of: find.byType(EventPopover), matching: find.text('My events')),
      findsOneWidget,
    );
    expect(find.textContaining('Added by'), findsNothing);
    expect(backend.calendarActivityReads, isEmpty);
    // Local pages take no comments until they are on Server.
    expect(find.byType(ReplyField), findsNothing);
  });

  testWidgets('Enter on a focused event opens it, and Escape closes it', (tester) async {
    await pumpShell(tester, backend: _family());
    await tester.tap(find.text('Calendar'));
    await tester.pumpAndSettle();
    Focus.of(tester.element(find.text('18:00 Dinner'))).requestFocus();
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(find.text('Open page'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Open page'), findsNothing);
  });

  testWidgets('the page’s comments show, and a reply goes to its thread', (tester) async {
    final backend = _family();
    _commented(backend);
    await pumpShell(tester, backend: backend);
    await _openDinner(tester);

    expect(find.text('Bring chairs'), findsOneWidget);
    expect(find.text('Which one?'), findsNothing);

    await tester.enterText(find.byType(ReplyField), 'I’ll bring two');
    await tester.tap(find.text('Comment'));
    await tester.pumpAndSettle();

    expect(backend.threadOps, ['reply $_dinner c1: I’ll bring two']);
    expect(find.text('I’ll bring two'), findsNothing);
  });

  group('a typed reply is asked about before it is lost by', () {
    final leaves = <String, Future<void> Function(WidgetTester tester)>{
      'Open page': (tester) => tester.tap(find.text('Open page')),
      'Delete': (tester) => tester.tap(find.text('Delete')),
      'Escape': (tester) => tester.sendKeyEvent(LogicalKeyboardKey.escape),
      'a click outside': (tester) => tester.tapAt(const Offset(4, 4)),
      'the close button': (tester) => tester.tap(find.byIcon(AppIcons.close).last),
    };
    for (final MapEntry(key: how, value: leave) in leaves.entries) {
      testWidgets(how, (tester) async {
        final backend = _family();
        _commented(backend);
        await pumpShell(tester, backend: backend);
        await _openDinner(tester);
        await tester.enterText(find.byType(ReplyField), 'I’ll bring two');

        await leave(tester);
        await tester.pumpAndSettle();
        await tester.tap(find.text('Keep editing'));
        await tester.pumpAndSettle();
        expect(find.byType(EventPopover), findsOneWidget);
        expect(find.text('I’ll bring two'), findsOneWidget);
        expect(find.text('Body of Dinner.'), findsNothing);
        expect(backend.pages['server'], contains(_dinner));

        await leave(tester);
        await discardTyped(tester);
        await tester.pumpAndSettle();
        expect(find.byType(EventPopover), findsNothing);
        expect(backend.threadOps, isEmpty);
        expect(find.text('Body of Dinner.'), how == 'Open page' ? findsOneWidget : findsNothing);
        expect(
          find.text('Moved Dinner to the Bin.'),
          how == 'Delete' ? findsOneWidget : findsNothing,
        );
      });
    }
  });

  testWidgets('a member who can only view reads the comments but can’t reply or delete', (
    tester,
  ) async {
    final backend = _family()..calendarAccess[_calendar] = (true, CalendarLevel.view);
    _commented(backend);
    await pumpShell(tester, backend: backend);
    await _openDinner(tester);

    expect(find.text('Bring chairs'), findsOneWidget);
    expect(find.byType(ReplyField), findsNothing);
    expect(find.text('Delete'), findsNothing);
    expect(find.text('Open page'), findsOneWidget);
  });

  testWidgets('offline, the first comment is queued and says it is sent', (tester) async {
    final backend = _family()..threadsQueue = true;
    await pumpShell(tester, backend: backend);
    await _openDinner(tester);
    expect(find.text('No comments yet.'), findsOneWidget);

    await tester.enterText(find.byType(ReplyField), 'Running late');
    await tester.tap(find.text('Comment'));
    await tester.pumpAndSettle();

    // A blank anchor starts a thread on the whole page.
    expect(backend.threadOps, ['start $_dinner : Running late']);
    expect(find.text('Sent. It shows for everyone once the server has it.'), findsOneWidget);
  });

  testWidgets('Delete moves the event to the Bin', (tester) async {
    final backend = _family();
    await pumpShell(tester, backend: backend);
    await _openDinner(tester);

    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();

    expect(find.text('Moved Dinner to the Bin.'), findsOneWidget);
    expect(find.text('18:00 Dinner'), findsNothing);
  });

  group('activity', () {
    CalendarInfo info(String path, String side) => CalendarInfo(
      path: path,
      title: 'Family',
      side: side,
      shared: true,
      level: CalendarLevel.owner,
    );

    testWidgets('lists 50 changes, then the older ones before the last shown', (tester) async {
      final backend = _family();
      backend.calendarActivity[_calendar] = [
        for (var at = 0; at < 60; at++) _change('c$at', _dinner, 'Jo', 1765180800 - at * 60),
      ];
      await pumpShell(tester, backend: backend);
      showCalendarActivity(
        tester.element(find.text('Calendar').first),
        shellWorkspace(tester),
        info(_calendar, 'server'),
      );
      await tester.pumpAndSettle();
      expect(find.text('Activity in Family'), findsOneWidget);
      expect(find.byType(ChangeRow), findsNWidgets(50));

      await tester.ensureVisible(find.text('Show older changes'));
      await tester.tap(find.text('Show older changes'));
      await tester.pumpAndSettle();

      expect(backend.calendarActivityReads, [(_calendar, null), (_calendar, 'c49')]);
      expect(find.byType(ChangeRow), findsNWidgets(60));

      // Only an empty page ends the list, as a page can stop short of 50.
      await tester.ensureVisible(find.text('Show older changes'));
      await tester.tap(find.text('Show older changes'));
      await tester.pumpAndSettle();
      expect(backend.calendarActivityReads.last, (_calendar, 'c59'));
      expect(find.byType(ChangeRow), findsNWidgets(60));
      expect(find.text('Show older changes'), findsNothing);
    });

    testWidgets('a Local calendar says when activity shows, and reads none', (tester) async {
      final backend = await pumpShell(tester);
      showCalendarActivity(
        tester.element(find.text('Calendar').first),
        shellWorkspace(tester),
        info('Trips.md', 'local'),
      );
      await tester.pumpAndSettle();

      expect(find.text('Activity shows once the calendar is on Server.'), findsOneWidget);
      expect(backend.calendarActivityReads, isEmpty);
    });
  });

  testWidgets('on a phone the event rises as a sheet', (tester) async {
    final backend = _family();
    backend.properties[_dinner] = {'date': todayDay()};
    await pumpShell(tester, backend: backend, size: const Size(390, 844));
    shellWorkspace(tester)
      ..openCalendar()
      ..calendar.setMode(CalendarMode.agenda);
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(of: find.byType(EventChip), matching: find.text('Dinner')));
    await tester.pumpAndSettle();

    expect(find.byType(BottomSheet), findsOneWidget);
    expect(find.text('Open page'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the Menu key on a focused event offers its details', (tester) async {
    await pumpShell(tester, backend: _family());
    await tester.tap(find.text('Calendar'));
    await tester.pumpAndSettle();
    Focus.of(tester.element(find.text('18:00 Dinner'))).requestFocus();
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.contextMenu);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show details'));
    await tester.pumpAndSettle();

    expect(find.byType(EventChip), findsWidgets);
    expect(find.text('Open page'), findsOneWidget);
  });
}
