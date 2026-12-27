// A finger scrolls and doesn't pick things up: on touch whatever drags lifts after a long
// press, a mouse lifts it at once. And a tablet's sidebar: its buttons in sight, its
// sections' names whole enough to tell apart.
import 'dart:convert';

import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/editor/widgets/block_handle.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/calendar/day_cell.dart';
import 'package:cortexmd/src/ui/calendar/event_chip.dart';
import 'package:cortexmd/src/ui/github/issues_view.dart';
import 'package:cortexmd/src/ui/sidebar/pinned_section.dart';
import 'package:cortexmd/src/ui/sidebar/section_heading.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/sweep.dart';
import 'support/tiptap.dart';

const _tablet = Size(834, 1112);
const _phone = Size(390, 844);
// Wide enough for the Issues view's header beside the sidebar.
const _wideTablet = Size(1440, 900);
const _sizes = {'tablet': _tablet, 'phone': _phone};

// A quick swipe by a finger, `by` in all.
Future<void> _swipe(WidgetTester tester, Offset from, Offset by) async {
  final finger = await tester.startGesture(from);
  for (var step = 0; step < 8; step++) {
    await finger.moveBy(by / 8);
    await tester.pump(const Duration(milliseconds: 16));
  }
  await finger.up();
  await tester.pumpAndSettle();
}

// Drags from `from` to `to`: a finger holds first, a mouse moves at once.
Future<void> _drag(
  WidgetTester tester,
  Offset from,
  Offset to, {
  PointerDeviceKind kind = PointerDeviceKind.touch,
}) async {
  final pointer = await tester.startGesture(from, kind: kind);
  if (kind == PointerDeviceKind.touch) await tester.pump(const Duration(milliseconds: 600));
  await pointer.moveTo(Offset.lerp(from, to, 0.5)!);
  await tester.pump(const Duration(milliseconds: 16));
  await pointer.moveTo(to);
  await tester.pump(const Duration(milliseconds: 16));
  await pointer.up();
  await tester.pumpAndSettle();
}

// Swipes what `of` finds by `by`: its scroller follows, less the slop a swipe starts with.
Future<void> _swipeScrolls(WidgetTester tester, Finder of, Offset by) async {
  final axis = by.dx == 0 ? Axis.vertical : Axis.horizontal;
  final position = Scrollable.of(tester.element(of), axis: axis).position;
  final before = position.pixels;
  await _swipe(tester, tester.getCenter(of), by);
  expect(position.pixels - before, greaterThanOrEqualTo(by.distance - 2 * kTouchSlop));
}

Finder _row(String title) => find.descendant(of: find.byType(RowBody), matching: find.text(title));

Finder _pinned(String title) =>
    find.descendant(of: find.byType(PinnedSection), matching: find.text(title));

// Enough pages for the tree to scroll.
FakeBackend _manyPages([FakeBackend? backend]) {
  final fake = backend ?? FakeBackend();
  for (var i = 10; i < 50; i++) {
    fake.pages['local']!['Z $i.md'] = 'Z $i';
  }
  return fake;
}

Future<FakeBackend> _tree(WidgetTester tester) =>
    pumpShell(tester, backend: _manyPages(), size: _tablet);

Future<FakeBackend> _pins(WidgetTester tester) {
  final device = MemoryDeviceStore()
    ..write('pins:/vault', ['Journal.md', 'Reading list.md', 'Projects.md']);
  return pumpShell(
    tester,
    backend: _manyPages(FakeBackend(device: device)),
    size: _tablet,
  );
}

Future<FakeBackend> _folder(WidgetTester tester, PageMode mode, Size size) async {
  final backend = FakeBackend()
    ..properties['Projects/Native app.md'] = {'status': 'backlog', 'date': _beside}
    ..properties['Projects/Editor spike.md'] = {'status': 'active'};
  await pumpShell(tester, backend: backend, size: size);
  shellWorkspace(tester).openPage('Projects.md', 'Projects');
  await tester.pumpAndSettle();
  shellWorkspace(tester).views.set('Projects.md', mode);
  await tester.pumpAndSettle();
  return backend;
}

final _today = todayDay();
// A day beside today in the same week, so it shows in Month and Week. Events start there:
// today's cell has the + over its chips on a tablet.
final _beside = DateTime.parse(_today).weekday == DateTime.sunday
    ? addDays(_today, 1)
    : addDays(_today, -1);

Finder _cell(String day) => find.byWidgetPredicate((w) => w is DayCell && w.day == day);

Finder _chip(String title) =>
    find.ancestor(of: find.textContaining(title), matching: find.byType(EventChip)).first;

Future<FakeBackend> _calendar(WidgetTester tester, Size size, {String? mode}) async {
  final backend = FakeBackend()..properties['Journal.md'] = {'date': _beside, 'time': '09:30'};
  await pumpShell(tester, backend: backend, size: size);
  shellWorkspace(tester).openCalendar();
  await tester.pumpAndSettle();
  if (mode != null) {
    await tester.tap(find.text(mode));
    await tester.pumpAndSettle();
  }
  return backend;
}

const _issue = 'Calendar week view drops all-day events';

Future<FakeBackend> _issues(WidgetTester tester, Size size) async {
  final backend = await pumpShell(tester, size: size);
  shellWorkspace(tester).openIssues();
  await tester.pumpAndSettle();
  await tester.tap(find.descendant(of: find.byType(IssuesView), matching: find.text('Board')));
  await tester.pumpAndSettle();
  return backend;
}

Future<void> _tabs(WidgetTester tester) async {
  await pumpShell(tester, size: _tablet);
  final tabs = shellWorkspace(tester).tabs;
  for (var i = 1; i <= 20; i++) {
    tabs.open(PageTarget('Page $i.md', 'Page $i'));
  }
  tabs.showNumbered(1);
  await tester.pumpAndSettle();
}

List<String> _tabTitles(WidgetTester tester) => [
  for (final tab in shellWorkspace(tester).tabs.tabs.value) tabTitle(tab.target.value),
];

Finder _tab(String title) =>
    find.byWidgetPredicate((w) => w is TabFace && tabTitle(w.target) == title);

final _lines = doc([for (var i = 0; i < 80; i++) p('line $i')]);

String _text(Map<String, Object?> body) => jsonEncode(body);

void main() {
  group('a swipe by a finger scrolls and moves nothing', () {
    testWidgets('on a sidebar row on a tablet', (tester) async {
      final backend = await _tree(tester);
      final pages = {...backend.pages['local']!};
      await _swipeScrolls(tester, _row('Journal'), const Offset(0, -160));
      expect(backend.pages['local'], pages);
    });

    testWidgets('on a pinned row on a tablet', (tester) async {
      await _pins(tester);
      final pins = shellWorkspace(tester).pins.paths;
      final before = [...pins.value];
      await _swipeScrolls(tester, _pinned('Reading list'), const Offset(0, -120));
      expect(pins.value, before);
    });

    for (final MapEntry(key: name, value: size) in _sizes.entries) {
      testWidgets('on a folder board’s card on a $name', (tester) async {
        final backend = await _folder(tester, PageMode.kanban, size);
        await _swipeScrolls(tester, find.text('Editor spike').last, const Offset(-160, 0));
        expect(backend.properties['Projects/Editor spike.md']!['status'], 'active');
      });

      testWidgets('on a folder calendar’s page on a $name', (tester) async {
        final backend = await _folder(tester, PageMode.calendar, size);
        await _swipe(tester, tester.getCenter(_chip('Native app')), const Offset(0, 120));
        expect(backend.properties['Projects/Native app.md']!['date'], _beside);
      });

      testWidgets('on a month’s event on a $name', (tester) async {
        final backend = await _calendar(tester, size);
        await _swipe(tester, tester.getCenter(_chip('Journal')), const Offset(0, 120));
        expect(backend.properties['Journal.md']!['date'], _beside);
      });
    }

    testWidgets('on an issues board’s card on a phone', (tester) async {
      final backend = await _issues(tester, _phone);
      await _swipeScrolls(tester, find.text(_issue), const Offset(-160, 0));
      expect(backend.github.statusMoves, isEmpty);
    });

    // The board fits here, so the swipe goes on to the next column.
    testWidgets('on an issues board’s card on a tablet', (tester) async {
      final backend = await _issues(tester, _wideTablet);
      final from = tester.getCenter(find.text(_issue));
      final column = tester.getCenter(find.textContaining('In progress  '));
      await _swipe(tester, from, Offset(column.dx - from.dx, 80));
      expect(backend.github.statusMoves, isEmpty);
    });

    testWidgets('along a week’s hours, on an event on a phone', (tester) async {
      final backend = await _calendar(tester, _phone, mode: 'Week');
      await tester.ensureVisible(_chip('Journal'));
      await tester.pumpAndSettle();
      await _swipeScrolls(tester, _chip('Journal'), const Offset(0, -120));
      expect(backend.properties['Journal.md']!['date'], _beside);
    });

    testWidgets('on a tab on a tablet', (tester) async {
      await _tabs(tester);
      final before = _tabTitles(tester);
      await _swipeScrolls(tester, _tab('Page 2'), const Offset(-160, 0));
      expect(_tabTitles(tester), before);
    });

    for (final MapEntry(key: name, value: size) in _sizes.entries) {
      testWidgets('on a block’s handle on a $name', (tester) async {
        final backend = FakeBackend()..bodies[editorPage] = _text(_lines);
        await pumpShell(tester, backend: backend, size: size);
        shellWorkspace(tester).openPage(editorPage, 'Journal');
        await tester.pumpAndSettle();
        final editor = tester.widget<LineRow>(find.byType(LineRow).first).editor;
        final before = editor.toJsonString();
        final handle = find.byType(BlockHandle).at(3);
        final position = Scrollable.of(tester.element(handle)).position;
        await _swipe(tester, tester.getCenter(handle), const Offset(0, -200));
        expect(position.pixels, greaterThan(0));
        expect(editor.toJsonString(), before);
      });
    }
  });

  group('held for a moment, then moved, a finger drags', () {
    testWidgets('a sidebar row into another', (tester) async {
      final backend = await _tree(tester);
      await _drag(
        tester,
        tester.getCenter(_row('Journal')),
        tester.getCenter(_row('Reading list')),
      );
      expect(backend.pages['local'], contains('Reading list/Journal.md'));
    });

    testWidgets('a pin to a new place', (tester) async {
      await _pins(tester);
      await _drag(
        tester,
        tester.getCenter(_pinned('Projects')),
        tester.getTopLeft(_pinned('Journal')) + const Offset(4, 2),
      );
      expect(shellWorkspace(tester).pins.paths.value, [
        'Projects.md',
        'Journal.md',
        'Reading list.md',
      ]);
    });

    testWidgets('a folder board’s card to another column', (tester) async {
      final backend = await _folder(tester, PageMode.kanban, _tablet);
      await _drag(
        tester,
        tester.getCenter(find.text('Editor spike').last),
        tester.getCenter(find.textContaining('Review').last) + const Offset(0, 80),
      );
      expect(backend.properties['Projects/Editor spike.md']!['status'], 'review');
    });

    testWidgets('a folder calendar’s page to another day', (tester) async {
      final backend = await _folder(tester, PageMode.calendar, _tablet);
      await _drag(tester, tester.getCenter(_chip('Native app')), tester.getCenter(_cell(_today)));
      expect(backend.properties['Projects/Native app.md']!['date'], _today);
    });

    testWidgets('a month’s event to another day', (tester) async {
      final backend = await _calendar(tester, _tablet);
      await _drag(tester, tester.getCenter(_chip('Journal')), tester.getCenter(_cell(_today)));
      expect(backend.properties['Journal.md']!['date'], _today);
    });

    testWidgets('an issue to another column', (tester) async {
      final backend = await _issues(tester, _wideTablet);
      final from = tester.getCenter(find.text(_issue));
      final column = tester.getCenter(find.textContaining('In progress  '));
      await _drag(tester, from, Offset(column.dx, from.dy + 80));
      expect(backend.github.statusMoves, hasLength(1));
    });

    testWidgets('a tab to another’s place', (tester) async {
      await _tabs(tester);
      final before = _tabTitles(tester);
      await _drag(tester, tester.getCenter(_tab('Page 2')), tester.getCenter(_tab('Page 1')));
      expect(_tabTitles(tester), isNot(before));
      expect(_tabTitles(tester).indexOf('Page 2'), before.indexOf('Page 1'));
    });

    testWidgets('a block by its handle', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      final from = tester.getCenter(find.byType(BlockHandle).at(1));
      await _drag(tester, from, tester.getCenter(find.text('line 4')) + const Offset(0, 16));
      expect(
        [for (var i = 0; i < 5; i++) editor.document.byId(editor.idAt(i))!.text],
        ['line 0', 'line 2', 'line 3', 'line 4', 'line 1'],
      );
    });

    testWidgets('and let go unmoved, a row or a pin opens its menu', (tester) async {
      await _pins(tester);
      for (final row in [_row('Journal'), _pinned('Reading list')]) {
        await tester.longPress(row);
        await tester.pumpAndSettle();
        expect(find.bySemanticsLabel('Menu'), findsOneWidget);
        await tester.tapAt(const Offset(800, 1000));
        await tester.pumpAndSettle();
      }
    });
  });

  group('a mouse drags at once', () {
    const mouse = PointerDeviceKind.mouse;

    testDesktop('a sidebar row, a pin and a tab', (tester) async {
      final device = MemoryDeviceStore()..write('pins:/vault', ['Journal.md', 'Projects.md']);
      final backend = await pumpShell(tester, backend: FakeBackend(device: device));
      await _drag(
        tester,
        tester.getCenter(_pinned('Projects')),
        tester.getTopLeft(_pinned('Journal')) + const Offset(4, 2),
        kind: mouse,
      );
      expect(shellWorkspace(tester).pins.paths.value, ['Projects.md', 'Journal.md']);
      await _drag(
        tester,
        tester.getCenter(_row('Journal')),
        tester.getCenter(_row('Reading list')),
        kind: mouse,
      );
      expect(backend.pages['local'], contains('Reading list/Journal.md'));
      final tabs = shellWorkspace(tester).tabs;
      tabs.open(const PageTarget('A.md', 'A'));
      tabs.open(const PageTarget('B.md', 'B'));
      await tester.pumpAndSettle();
      await _drag(tester, tester.getCenter(_tab('B')), tester.getCenter(_tab('A')), kind: mouse);
      expect(_tabTitles(tester).indexOf('B'), lessThan(_tabTitles(tester).indexOf('A')));
    });

    testDesktop('a folder board’s card', (tester) async {
      final backend = await _folder(tester, PageMode.kanban, const Size(1440, 900));
      await _drag(
        tester,
        tester.getCenter(find.text('Editor spike').last),
        tester.getCenter(find.textContaining('Review').last) + const Offset(0, 80),
        kind: mouse,
      );
      expect(backend.properties['Projects/Editor spike.md']!['status'], 'review');
    });

    testDesktop('a folder calendar’s page', (tester) async {
      final backend = await _folder(tester, PageMode.calendar, const Size(1440, 900));
      await _drag(
        tester,
        tester.getCenter(_chip('Native app')),
        tester.getCenter(_cell(_today)),
        kind: mouse,
      );
      expect(backend.properties['Projects/Native app.md']!['date'], _today);
    });

    testDesktop('an event', (tester) async {
      final backend = await _calendar(tester, const Size(1440, 900));
      await _drag(
        tester,
        tester.getCenter(_chip('Journal')),
        tester.getCenter(_cell(_today)),
        kind: mouse,
      );
      expect(backend.properties['Journal.md']!['date'], _today);
    });

    testDesktop('an issue', (tester) async {
      final backend = await _issues(tester, const Size(1440, 900));
      final from = tester.getCenter(find.text(_issue));
      final column = tester.getCenter(find.textContaining('In progress  '));
      await _drag(tester, from, Offset(column.dx, from.dy + 80), kind: mouse);
      expect(backend.github.statusMoves, hasLength(1));
    });

    testDesktop('a block', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      final handle = find.byType(BlockHandle).at(1);
      final from = tester.getCenter(handle);
      final over = await tester.createGesture(kind: mouse);
      await over.addPointer(location: from);
      await tester.pumpAndSettle();
      await over.removePointer();
      final to = tester.getCenter(find.text('line 4')) + const Offset(0, 16);
      await _drag(tester, from, to, kind: mouse);
      expect(editor.document.byId(editor.idAt(4))!.text, 'line 1');
    });
  });

  group('the sidebar on a tablet', () {
    testWidgets('a tap anywhere along a row opens its page or a button in sight', (tester) async {
      await pumpShell(tester, size: _tablet);
      final workspace = shellWorkspace(tester);
      final row = find.ancestor(of: _row('Projects'), matching: find.byType(PageRow));
      final rect = tester.getRect(row);
      for (var x = rect.left + 4; x < rect.right; x += 8) {
        workspace.openTasks();
        await tester.pumpAndSettle();
        final pages = workspace.sidebar.treesShown.value;
        await tester.tapAt(Offset(x, rect.center.dy));
        await tester.pumpAndSettle();
        final opened = workspace.tabs.currentPath.value == 'Projects.md';
        final menu = find.bySemanticsLabel('Menu').evaluate().isNotEmpty;
        final unfolded = find.bySemanticsLabel('Fold Projects').evaluate().isNotEmpty;
        expect(opened || menu || unfolded, isTrue, reason: 'x $x');
        expect(workspace.sidebar.treesShown.value, pages, reason: 'nothing made at x $x');
        if (menu) {
          await tester.tapAt(const Offset(800, 1000));
          await tester.pumpAndSettle();
        }
        if (unfolded) {
          await tester.tap(find.bySemanticsLabel('Fold Projects'));
          await tester.pumpAndSettle();
        }
      }
      final button = find.bySemanticsLabel('Options for Projects');
      expect(
        tester.widgetList<Opacity>(find.ancestor(of: button, matching: find.byType(Opacity))),
        everyElement(isA<Opacity>().having((o) => o.opacity, 'opacity', 1)),
      );
      expect(find.bySemanticsLabel('Add a page inside Projects'), findsNothing);
    });

    testWidgets('each section’s heading shows the start of its name at every size', (tester) async {
      await sweep(
        tester,
        widths: sweepWidths.where((width) => width >= 768),
        open: () async {
          // Tall enough to build every row.
          await pumpShell(tester, backend: FakeBackend(paired: true), size: const Size(1440, 2000));
          final sidebar = shellWorkspace(tester).sidebar;
          await tester.tap(find.bySemanticsLabel('Unfold Projects').first);
          await tester.pumpAndSettle();
          for (final section in sidebar.sections.value) {
            sidebar.toggleSection(section.id);
          }
          await tester.pumpAndSettle();
        },
        check: (at) async {
          for (final section in shellWorkspace(tester).sidebar.sections.value) {
            final name = find.descendant(
              of: find.widgetWithText(SectionHeading, section.name),
              matching: find.text(section.name),
            );
            // A short window scrolls the sections; each is built in a tall one.
            if (name.evaluate().isEmpty && tester.view.physicalSize.height < 900) continue;
            expect(name, findsOneWidget, reason: '${section.name} $at');
            final drawn = tester.renderObject<RenderParagraph>(name);
            final start = TextPainter(
              text: TextSpan(
                text: section.name.length > 6 ? '${section.name.substring(0, 6)}…' : section.name,
                style: (drawn.text as TextSpan).style,
              ),
              textDirection: TextDirection.ltr,
              textScaler: drawn.textScaler,
            )..layout();
            expect(
              drawn.size.width,
              greaterThanOrEqualTo(start.width.floorToDouble()),
              reason: '${section.name} $at',
            );
            start.dispose();
          }
        },
      );
    });
  });
}
