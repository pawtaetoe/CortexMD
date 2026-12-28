// Small text read at 4.5:1 or more (WCAG 1.4.3) on every fill it can sit on, at rest and
// under the pointer.
import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/calendar/agenda_view.dart';
import 'package:cortexmd/src/ui/github/branches_view.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/phone/bottom_nav.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/tasks/tasks_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/contrast.dart';
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _team = SpaceInfo(
  slug: 'team',
  name: 'Team',
  role: 'owner',
  agents: 'read_write',
  archived: false,
  members: 1,
  repos: [],
);

Finder _in(Type view, String text) =>
    find.descendant(of: find.byType(view), matching: find.text(text));

void _expectReadable(WidgetTester tester, Finder text, List<Color> fills) {
  final ink = tester.widget<Text>(text).style!.color!;
  for (final fill in fills) {
    expect(contrast(ink, fill), greaterThanOrEqualTo(4.5), reason: '$text on $fill');
  }
}

void main() {
  for (final (brightness, palette) in [
    (Brightness.light, Palette.light),
    (Brightness.dark, Palette.dark),
  ]) {
    group('in ${brightness.name}', () {
      Future<void> pump(WidgetTester tester, {FakeBackend? backend, Size? size}) async {
        tester.platformDispatcher.platformBrightnessTestValue = brightness;
        addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
        await pumpShell(tester, backend: backend, size: size ?? const Size(1440, 900));
      }

      testWidgets('the bottom bar’s current place', (tester) async {
        await pump(tester, size: const Size(390, 844));
        _expectReadable(tester, _in(BottomNav, 'Pages'), [palette.sidebar]);
        _expectReadable(tester, _in(BottomNav, 'Search'), [palette.sidebar]);
      });

      testWidgets('Tasks’ Today and a group’s count', (tester) async {
        await pump(tester, backend: FakeBackend()..taskItems.addAll(sampleTasks()));
        await tester.tap(_in(Sidebar, 'Tasks'));
        await tester.pumpAndSettle();
        await tester.tap(_in(TasksView, 'Board'));
        await tester.pumpAndSettle();
        // The group's name, then its count; a card's own "Today" is elsewhere.
        final words = find.descendant(
          of: find.byWidgetPredicate(
            (widget) =>
                widget is Semantics && (widget.properties.label?.startsWith('Today, ') ?? false),
          ),
          matching: find.byType(Text),
        );
        expect(words, findsNWidgets(2));
        for (final text in [words.first, words.last]) {
          _expectReadable(tester, text, [palette.page, palette.codeFill]);
        }
      });

      // What a row on the page shows through, at rest and under the pointer.
      final rowFills = [palette.page, Color.alphaBlend(palette.hover, palette.page)];

      testWidgets('the space a task’s page is in', (tester) async {
        final backend = FakeBackend()
          ..spaceList.add(_team)
          ..taskItems.add(taskItem('space:team:Plans.md', 'Plans', 'Book the room'));
        await pump(tester, backend: backend);
        await tester.tap(_in(Sidebar, 'Tasks'));
        await tester.pumpAndSettle();
        _expectReadable(tester, _in(TaskRow, 'Team'), rowFills);
      });

      testWidgets('the Agenda’s heading for today', (tester) async {
        final backend = FakeBackend()
          ..properties['Journal.md'] = {'date': todayDay(), 'time': '09:30'};
        await pump(tester, backend: backend);
        await tester.tap(_in(Sidebar, 'Calendar'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Agenda'));
        await tester.pumpAndSettle();
        final today = find.descendant(
          of: find.byType(AgendaHeading),
          matching: find.textContaining(', today'),
        );
        _expectReadable(tester, today, [palette.page]);
      });

      testWidgets('a branch’s open pull request', (tester) async {
        await pump(tester);
        shellWorkspace(tester).openCode(localSection, CodeItem.branches);
        await tester.pumpAndSettle();
        _expectReadable(tester, _in(BranchesView, 'Pull request #21'), rowFills);
      });

      testWidgets('the sidebar’s Pages and GitHub headings', (tester) async {
        await pump(tester);
        final fills = [
          palette.sidebar,
          palette.selected,
          Color.alphaBlend(palette.hover, palette.sidebar),
        ];
        _expectReadable(tester, _in(Sidebar, 'Pages'), fills);
        _expectReadable(tester, _in(Sidebar, 'octo/notes'), fills);
      });
    });
  }
}
