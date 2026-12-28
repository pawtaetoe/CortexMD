// What the views say while their first read runs, and a folder's rows when a later read fails: a
// skeleton named for what is read, a line over the calendar, and the reason with Try again.
import 'dart:async';

import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/ui/calendar/calendar_body.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/spaces/space_dialogs.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _team = SpaceInfo(
  slug: 'team',
  name: 'Team',
  role: 'owner',
  agents: 'read_write',
  archived: false,
  members: 2,
  repos: [],
);
const _refused = BridgeError(code: 'IO', message: 'The index is busy.');
const _unsearched = 'Couldn’t search these pages. The index is busy.';
const _unlisted = 'Couldn’t list the sub-pages. The index is busy.';

Future<void> _openTable(WidgetTester tester) async {
  final workspace = shellWorkspace(tester);
  workspace.views.set('Projects.md', PageMode.table);
  await workspace.openPage('Projects.md', 'Projects');
}

// Past the fades; the skeleton and the line move for as long as they show.
Future<void> _pump(WidgetTester tester) async {
  for (var frame = 0; frame < 4; frame++) {
    await tester.pump(const Duration(milliseconds: 200));
  }
}

void main() {
  for (final (read, label, open) in <(String, String, Future<void> Function(WidgetTester))>[
    ('bin', 'Reading the Bin', (tester) async => shellWorkspace(tester).openBin('local')),
    ('viewRows', 'Reading the pages', _openTable),
    (
      'history',
      'Reading history',
      (tester) async {
        final workspace = shellWorkspace(tester);
        await workspace.openPage('Journal.md', 'Journal');
        workspace.openHistory();
      },
    ),
    (
      'members',
      'Reading members',
      (tester) async =>
          unawaited(showMembers(tester.element(find.byType(Shell)), shellWorkspace(tester), _team)),
    ),
    ('calendar', 'Reading the calendar', (tester) async => shellWorkspace(tester).openCalendar()),
  ]) {
    testWidgets('says “$label” until it has', (tester) async {
      final fake = await pumpShell(tester);
      final gate = fake.readGates[read] = Completer();
      await open(tester);
      await _pump(tester);
      expect(find.bySemanticsLabel(label), findsOneWidget);

      gate.complete();
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel(label), findsNothing);
    });
  }

  testWidgets('the Bin says it is reading again after Try again', (tester) async {
    final fake = await pumpShell(tester);
    fake.readFailures['bin'] = _refused;
    shellWorkspace(tester).openBin('local');
    await tester.pumpAndSettle();
    fake.readFailures.clear();
    final gate = fake.readGates['bin'] = Completer();
    await tester.tap(find.text('Try again'));
    await _pump(tester);
    expect(find.bySemanticsLabel('Reading the Bin'), findsOneWidget);
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.text('Try again'), findsNothing);
  });

  group('the calendar’s line', () {
    Future<Finder> open(WidgetTester tester) async {
      await pumpShell(tester);
      shellWorkspace(tester).openCalendar();
      await tester.pumpAndSettle();
      return find.bySemanticsLabel('Reading the calendar');
    }

    testWidgets('has nothing left to read once the first read is in', (tester) async {
      await open(tester);
      final calendar = shellWorkspace(tester).calendar;
      final fake = shellWorkspace(tester).backend as FakeBackend;
      // Sunday first in the tests' locale.
      expect(calendar.weekStart, 0);
      final shown = monthDays(calendar.day.value, 0);
      expect(fake.calendarReads.single, (shown.first, shown.last));
    });

    testWidgets('shows for days not read yet, not for the same ones read again', (tester) async {
      final line = await open(tester);
      final workspace = shellWorkspace(tester);
      final fake = workspace.backend as FakeBackend;
      final gate = fake.readGates['calendar'] = Completer();
      workspace.calendar.changed();
      await _pump(tester);
      expect(line, findsNothing);

      workspace.calendar.step(1);
      await _pump(tester);
      expect(line, findsOneWidget);
      gate.complete();
      await tester.pumpAndSettle();
      expect(line, findsNothing);
    });

    testWidgets('moves nothing, and gives way to the reason when the read fails', (tester) async {
      final line = await open(tester);
      final workspace = shellWorkspace(tester);
      final fake = workspace.backend as FakeBackend;
      final grid = tester.getRect(find.byType(CalendarBody));
      final gate = fake.readGates['calendar'] = Completer();
      workspace.calendar.step(1);
      await _pump(tester);
      expect(line, findsOneWidget);
      expect(tester.getRect(find.byType(CalendarBody)), grid);

      fake.readFailures['calendar'] = _refused;
      gate.complete();
      await tester.pumpAndSettle();
      expect(line, findsNothing);
      expect(find.textContaining('Couldn’t read the calendar.'), findsOneWidget);
    });
  });

  group('a folder’s rows', () {
    Future<FakeBackend> open(WidgetTester tester) async {
      final fake = await pumpShell(tester);
      await _openTable(tester);
      await tester.pumpAndSettle();
      expect(find.text('Native app'), findsWidgets);
      return fake;
    }

    testWidgets('stay when a search fails, with why and Try again above them', (tester) async {
      final fake = await open(tester);
      final rows = find.text('Native app').evaluate().length;
      fake.readFailures['viewRows'] = _refused;
      await tester.enterText(find.widgetWithText(TextField, 'Search').last, 'zebra');
      await tester.pumpAndSettle(const Duration(milliseconds: 400));
      expect(find.text(_unsearched), findsOneWidget);
      expect(find.text('Native app').evaluate(), hasLength(rows));

      fake.readFailures.clear();
      await tester.tap(find.text('Try again'));
      await tester.pumpAndSettle();
      expect(find.text(_unsearched), findsNothing);
      expect(find.text('Try again'), findsNothing);
      // The search it retried found nothing.
      expect(find.text('Native app').evaluate().length, lessThan(rows));
    });

    testWidgets('stay when they can’t be listed again, until a read works', (tester) async {
      final fake = await open(tester);
      final changed = AppEvent(name: 'vault-changed', payload: '["Projects/Native app.md"]');
      fake.readFailures['viewRows'] = _refused;
      fake.eventSink.add(changed);
      await tester.pumpAndSettle(const Duration(milliseconds: 400));
      expect(find.text(_unlisted), findsOneWidget);
      expect(find.text('Native app'), findsWidgets);

      fake.readFailures.clear();
      fake.eventSink.add(changed);
      await tester.pumpAndSettle(const Duration(milliseconds: 400));
      expect(find.text(_unlisted), findsNothing);
    });

    testWidgets('never read, say why in their place, and that Try again reads them', (
      tester,
    ) async {
      final fake = await pumpShell(tester);
      fake.readFailures['viewRows'] = _refused;
      await _openTable(tester);
      await tester.pumpAndSettle();
      expect(find.text(_unlisted), findsOneWidget);

      fake.readFailures.clear();
      final gate = fake.readGates['viewRows'] = Completer();
      await tester.tap(find.text('Try again'));
      await _pump(tester);
      expect(find.bySemanticsLabel('Reading the pages'), findsOneWidget);
      gate.complete();
      await tester.pumpAndSettle();
      expect(find.text('Native app'), findsWidgets);
    });
  });
}
