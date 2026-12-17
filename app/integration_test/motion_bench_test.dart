// The worst frame of each interaction that moves things, through the real app-core in a
// throwaway home folder: from the action until its motion has settled, 20 rounds each.
// - Sidebar unfold and fold, tab switch, calendar cursor, Tasks board tick, folder table
//   sort and row move, folder board drag, page menu and share dialog open.
// - The sidebar over 10,000 pages and Settings: wheel scroll and trackpad flick.
// - A 10,000-line page: an H2 over 200 paragraphs unfolding, scroll, wheel, trackpad flick
//   and hover.
// - A table-heavy page: open and scroll.
// - The Issues board drag over 300 issues.
// - A run's log of 2 MB: opening it and wheel scrolling it.
// No budgets: it prints p50, p95 and max, to compare commits. Run in profile mode (README).
import 'dart:async';
import 'dart:io';

import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/folder/saved_views.dart';
import 'package:cortexmd/src/rust/api/github_live.dart';
import 'package:cortexmd/src/rust/api/github_code.dart' show TreeEntry;
import 'package:cortexmd/src/rust/api/saved_views.dart';
import 'package:cortexmd/src/state/issues_state.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/state/tasks_state.dart';
import 'package:cortexmd/src/ui/folder/folder_board.dart';
import 'package:cortexmd/src/ui/folder/folder_table.dart';
import 'package:cortexmd/src/ui/github/issue_parts.dart';
import 'package:cortexmd/src/ui/github/log_view.dart';
import 'package:cortexmd/src/ui/github/pull_files_tab.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/wheel_scroll.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/share/share_dialog.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart' show MaterialApp, Scaffold;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/support/fake_backend.dart';
import '../test/support/fake_github.dart';
import '../test/support/shell_harness.dart';
import 'support/bench_vault.dart';
import 'support/frame_timer.dart';
import 'support/real_app.dart';

const _pages = 10000;
const _rounds = 20;
const _settle = Duration(milliseconds: 300);
const _frame = Duration(milliseconds: 16);
// A board column's width and its gap, as folder_board.dart lays them out.
const _columnPitch = 276.0;

// A 10,000-line page: an H2 over 200 paragraphs near the top, then editor_test's mix.
String _longPage() {
  final out = StringBuffer('# Long\n\n## Folded\n');
  for (var i = 0; i < 200; i++) {
    out
      ..writeln()
      ..writeln('Line $i under the folded heading, with **bold** and a [[Page $i]] link.');
  }
  for (var i = 0; i < 960; i++) {
    out
      ..writeln()
      ..writeln('## Section $i')
      ..writeln()
      ..writeln('Paragraph $i with **bold**, *italic*, `code` and a [[Page $i]] link.')
      ..writeln()
      ..writeln('- bullet $i a')
      ..writeln('- bullet $i b')
      ..writeln('  - nested $i')
      ..writeln()
      ..writeln('- [ ] task $i');
  }
  return out.toString();
}

// 30 tables of 30 rows and 4 columns, each under a heading.
String _tablesPage() {
  final out = StringBuffer('# Tables\n');
  for (var table = 0; table < 30; table++) {
    out
      ..writeln()
      ..writeln('## Table $table')
      ..writeln()
      ..writeln('| Name | Status | Owner | Notes |')
      ..writeln('| --- | --- | --- | --- |');
    for (var row = 0; row < 30; row++) {
      out.writeln(
        '| Row $row | ${row.isEven ? 'open' : 'done'} | Owner $row | **note** $table.$row |',
      );
    }
  }
  return out.toString();
}

// The editor showing the page whose first line is `title`, once its rows are built.
Future<EditorController> _editorOf(WidgetTester tester, String title) async {
  final row = find.byWidgetPredicate(
    (widget) => widget is LineRow && widget.editor.lineAt(0).text == title,
  );
  final deadline = DateTime.now().add(const Duration(seconds: 20));
  while (row.evaluate().isEmpty) {
    if (DateTime.now().isAfter(deadline)) throw StateError('$title did not open in time.');
    await tester.pump(_settle);
  }
  return (row.evaluate().first.widget as LineRow).editor;
}

ScrollPosition _linesScroll(WidgetTester tester) => tester
    .state<ScrollableState>(
      find.descendant(of: find.byType(EditorView), matching: find.byType(Scrollable)).first,
    )
    .position;

// Drags from `from` by `by` in steps of 8 px a frame, as a hand would.
Future<void> _drag(WidgetTester tester, Offset from, Offset by) async {
  final gesture = await tester.startGesture(from);
  final steps = (by.distance / 8).ceil();
  for (var step = 0; step < steps; step++) {
    await gesture.moveBy(by / steps.toDouble());
    await tester.pump(_frame);
  }
  await gesture.up();
}

// Wheel notches of 100 px at `at`, one a frame, as a mouse wheel turned quickly.
Future<void> _wheel(WidgetTester tester, Offset at, double direction) async {
  for (var notch = 0; notch < 8; notch++) {
    tester.binding.handlePointerEvent(
      PointerScrollEvent(
        position: at,
        kind: PointerDeviceKind.mouse,
        scrollDelta: Offset(0, 100 * direction),
      ),
    );
    await tester.pump(_frame);
  }
}

// A two-finger trackpad flick at `at`: 30 px a frame for 10 frames, then the lift, whose
// run on WheelMomentum the timer's settle covers.
Future<void> _flick(WidgetTester tester, Offset at, double direction) async {
  final pointer = TestPointer(9, PointerDeviceKind.trackpad);
  final clock = Stopwatch()..start();
  tester.binding.handlePointerEvent(pointer.panZoomStart(at, timeStamp: clock.elapsed));
  for (var step = 1; step <= 10; step++) {
    tester.binding.handlePointerEvent(
      pointer.panZoomUpdate(at, pan: Offset(0, -30.0 * step * direction), timeStamp: clock.elapsed),
    );
    await tester.pump(_frame);
  }
  tester.binding.handlePointerEvent(pointer.panZoomEnd(timeStamp: clock.elapsed));
}

// The wheel, then a trackpad flick, down and back up over `list`, as `label`.
Future<void> _scrollRows(FrameTimer timer, WidgetTester tester, String label, Finder list) async {
  final at = tester.getCenter(list);
  for (var round = 0; round < _rounds; round++) {
    final direction = round.isEven ? 1.0 : -1.0;
    await timer.worst('$label wheel scroll', () => _wheel(tester, at, direction));
    await timer.worst('$label trackpad flick', () => _flick(tester, at, direction));
  }
}

// Marks a section's start, to see where a slow run is.
void _step(String what) {
  // ignore: avoid_print
  print('STEP ${DateTime.now().toIso8601String().substring(11, 19)} | $what');
}

// Each label's p50, p95 and max of its rounds' worst frames, printed as a table.
void _report(String title, Map<String, List<double>> samples) {
  final table = StringBuffer()
    ..writeln('$title, $_rounds rounds, worst frame in ms:')
    ..writeln('| Interaction | p50 | p95 | max |')
    ..writeln('| :--- | ---: | ---: | ---: |');
  for (final MapEntry(key: label, value: times) in samples.entries) {
    final sorted = [...times]..sort();
    table.writeln(
      '| $label | ${percentile(times, 0.5).toStringAsFixed(1)} '
      '| ${percentile(times, 0.95).toStringAsFixed(1)} | ${sorted.last.toStringAsFixed(1)} |',
    );
  }
  // ignore: avoid_print
  print(table);
}

// The app's binding: the wheel and a trackpad's lift run on WheelMomentum, as users see.
class _BenchBinding extends IntegrationTestWidgetsFlutterBinding with MomentumBinding {}

void main() {
  final binding = _BenchBinding();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;

  testWidgets('motion on 10,000 pages and a 10,000-line page', (tester) async {
    final home = throwawayHome();
    final vault = Directory('${home.path}/CortexMD');
    writeVault(vault, vaultPages(_pages));
    writeViewPages(vault, todayDay());
    File('${vault.path}/Long.md').writeAsStringSync(_longPage());
    File('${vault.path}/Tables.md').writeAsStringSync(_tablesPage());
    _step('App starting');
    final workspace = await startRealApp(tester, home);
    final timer = FrameTimer();
    final tabs = workspace.tabs;
    final sidebar = workspace.sidebar;
    Future<void> rest() => tester.pump(_settle);

    _step('Sidebar');
    final top = sidebar.rowsOf('local').value;
    final parent = top.firstWhere((shown) => shown.row.descendants > 0).row;
    for (var round = 0; round < _rounds; round++) {
      await timer.worst('Sidebar unfold and fold', () async => sidebar.toggle(parent.key));
    }
    await _scrollRows(
      timer,
      tester,
      'Sidebar',
      find.descendant(of: find.byType(Sidebar), matching: find.byType(CustomScrollView)),
    );

    _step('Tabs');
    await workspace.openPage(top[0].row.path!, top[0].row.title);
    tabs.open(PageTarget(top[1].row.path!, top[1].row.title));
    await rest();
    final ids = [for (final tab in tabs.tabs.value) tab.id];
    for (var round = 0; round < _rounds; round++) {
      await timer.worst('Tab switch', () async => tabs.select(ids[round % 2]));
    }

    _step('Calendar');
    workspace.openCalendar();
    await tester.pumpAndSettle();
    final calendar = workspace.calendar;
    for (var round = 0; round < _rounds; round++) {
      await timer.worst(
        'Calendar month cursor move',
        () async => calendar.moveCursor(addDays(calendar.cursor.value, round.isEven ? 1 : -1)),
      );
    }

    _step('Tasks board');
    // A task due this week ticked, then the list read again: it leaves its column, or
    // comes back to it.
    workspace.openTasks();
    final tasks = workspace.tasks;
    tasks.showLayout(TasksLayout.board);
    await tester.pumpAndSettle();
    final loaded = tasks.shown.value as TasksLoaded;
    final task = [...loaded.groups[TaskGroup.week]!, ...loaded.groups[TaskGroup.today]!].first;
    for (var round = 0; round < _rounds; round++) {
      await timer.worst('Tasks board tick', () async {
        await tasks.tick(task, round.isEven);
        await tasks.reload();
      });
    }

    _step('Folder table');
    // The Board's 200 rows as a table: sorted by priority one way then the other, then its
    // first row's priority changed so it moves to the end and back.
    final board = sidebar.rowsOf('local').value.firstWhere((shown) => shown.row.title == 'Board');
    final boardPath = board.row.path!;
    await workspace.openPage(boardPath, 'Board');
    workspace.views.set(boardPath, PageMode.table);
    await tester.pumpAndSettle();
    final folder = tester.widget<FolderTable>(find.byType(FolderTable)).folder;
    for (var round = 0; round < _rounds; round++) {
      final view = folder.view.value;
      await timer.worst(
        'Folder table sort',
        () async => folder.change(
          view.copyWith(
            sorts: [FolderViewSort(property: 'priority', descending: round.isOdd)],
          ),
        ),
      );
    }
    folder.change(
      folder.view.value.copyWith(
        sorts: [const FolderViewSort(property: 'priority', descending: false)],
      ),
    );
    await rest();
    final moved = folder.rows.value.first;
    for (var round = 0; round < _rounds; round++) {
      final row = folder.rows.value.firstWhere((each) => each.path == moved.path);
      await timer.worst(
        'Folder table row move',
        () => folder.edit(row, 'priority', round.isEven ? 99 : 0),
      );
    }

    _step('Folder board');
    // The same rows as a board by status: a card dragged to the next column and back. The
    // moved row ended at priority 0, so it heads whichever column it is in.
    workspace.views.set(boardPath, PageMode.kanban);
    await tester.pumpAndSettle();
    final title = moved.path.split('/').last.replaceAll('.md', '');
    final card = find.descendant(of: find.byType(FolderBoard), matching: find.text(title));
    for (var round = 0; round < _rounds; round++) {
      final at = tester.getCenter(card);
      await timer.worst(
        'Folder board drag',
        () => _drag(tester, at, Offset(round.isEven ? _columnPitch : -_columnPitch, 0)),
      );
    }
    workspace.views.set(boardPath, PageMode.document);
    await tester.pumpAndSettle();

    _step('Page menu and share dialog');
    final shell = tester.element(find.byType(Shell));
    // Popups go on the root navigator (popup.dart), so they close from there.
    void closePopup() => Navigator.of(shell, rootNavigator: true).pop();
    final pageMenu = find.byWidgetPredicate(
      (widget) => widget is Pressable && widget.label == 'Page menu',
    );
    for (var round = 0; round < _rounds; round++) {
      // A block body: onPressed returns the menu's future at runtime, which an arrow
      // would wait on, and that ends only when the menu closes.
      await timer.worst('Page menu open', () async {
        tester.widget<Pressable>(pageMenu.first).onPressed!();
      });
      closePopup();
      await rest();
    }
    _step('Share dialog');
    for (var round = 0; round < _rounds; round++) {
      await timer.worst(
        'Share dialog open',
        // Not awaited: its future ends only when the dialog closes.
        () async => unawaited(showShareDialog(shell, workspace, boardPath)),
      );
      closePopup();
      await rest();
    }

    _step('Settings');
    workspace.openSettings();
    await tester.pumpAndSettle();
    await _scrollRows(timer, tester, 'Settings', find.byType(SettingsView));

    _step('Long page');
    await workspace.openPage('Long.md', 'Long');
    final editor = await _editorOf(tester, 'Long');
    // ignore: avoid_print
    print('The long page opened as ${editor.lineCount} lines.');
    final folded = editor.idAt(editor.document.lines.indexWhere((line) => line.text == 'Folded'));
    for (var round = 0; round < _rounds; round++) {
      await timer.worst('H2 of 200 lines fold and unfold', () async => editor.toggleFold(folded));
    }

    _step('Long page scroll and wheel');
    final scroll = _linesScroll(tester);
    for (var round = 0; round < _rounds; round++) {
      await timer.worst('Long page scroll', () async {
        for (var step = 0; step < 30; step++) {
          scroll.jumpTo(scroll.pixels + (round.isEven ? 60 : -60));
          await tester.pump(_frame);
        }
      });
    }

    final lines = tester.getRect(find.byType(EditorView));
    for (var round = 0; round < _rounds; round++) {
      await timer.worst(
        'Long page wheel scroll',
        () => _wheel(tester, lines.center, round.isEven ? 1 : -1),
      );
    }
    for (var round = 0; round < _rounds; round++) {
      await timer.worst(
        'Long page trackpad flick',
        () => _flick(tester, lines.center, round.isEven ? 1 : -1),
      );
    }

    _step('Long page hover');
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: lines.topCenter + const Offset(0, 40));
    for (var round = 0; round < _rounds; round++) {
      await timer.worst('Long page hover', () async {
        for (var step = 0; step < 30; step++) {
          await mouse.moveBy(Offset(0, round.isEven ? 20 : -20));
          await tester.pump(_frame);
        }
      });
    }
    await mouse.removePointer();

    _step('Table-heavy page');
    for (var round = 0; round < _rounds; round++) {
      await workspace.openPage(top[0].row.path!, top[0].row.title);
      await rest();
      await timer.worst('Table-heavy page open', () async {
        await workspace.openPage('Tables.md', 'Tables');
        await _editorOf(tester, 'Tables');
      });
    }
    final tablesScroll = _linesScroll(tester);
    for (var round = 0; round < _rounds; round++) {
      await timer.worst('Table-heavy page scroll', () async {
        for (var step = 0; step < 30; step++) {
          tablesScroll.jumpTo(tablesScroll.pixels + (round.isEven ? 60 : -60));
          await tester.pump(_frame);
        }
      });
    }

    _step('Collecting');
    _report('Motion on $_pages pages', await timer.collect());
  }, timeout: const Timeout(Duration(minutes: 15)));

  // Over the in-memory GitHub: the drawing, not GitHub.
  testWidgets('Issues board drag on 300 issues', (tester) async {
    final fake = FakeBackend();
    fake.github.list
      ..clear()
      ..addAll([for (var number = 300; number > 0; number--) summaryOf(number, 'Issue $number')]);
    await pumpShell(tester, backend: fake);
    final workspace = shellWorkspace(tester);
    final timer = FrameTimer();
    workspace.openIssues();
    await tester.pumpAndSettle();
    workspace.issuesOf('local').showMode(IssuesMode.board);
    await tester.pumpAndSettle();

    // The first Todo card to In progress and back, aimed at each column's heading.
    final card = find.descendant(
      of: find.byType(IssueCard),
      matching: find.textContaining('Issue 300'),
    );
    // Headings read "Todo  12": the name, then the count.
    final todo = tester.getCenter(find.textContaining(RegExp('^Todo  '))).dx;
    final doing = tester.getCenter(find.textContaining(RegExp('^In progress  '))).dx;
    for (var round = 0; round < _rounds; round++) {
      final at = tester.getCenter(card.first);
      final to = round.isEven ? doing : todo;
      await timer.worst('Issues board drag', () => _drag(tester, at, Offset(to - at.dx, 0)));
    }

    _report('Issues board on 300 issues', await timer.collect());
  }, timeout: const Timeout(Duration(minutes: 5)));

  // Over the in-memory GitHub: the drawing of a 2 MB log (40,000 lines of about 50 characters
  // in 21 sections, the first error three quarters of the way down), not GitHub or the parser.
  testWidgets('Run log open and scroll on 2 MB', (tester) async {
    final fake = FakeBackend();
    fake.github.jobsOf[301] = [
      JobInfo(
        id: 7001,
        name: 'build',
        status: 'completed',
        conclusion: 'failure',
        durationSecs: 40,
        steps: const [],
        url: 'https://github.com/octo/notes/actions/runs/301/job/7001',
      ),
    ];
    fake.github.logOf[7001] = JobLog(
      sections: [
        for (var section = 0; section < 21; section++)
          LogSection(
            title: 'Step $section',
            lines: [
              for (var line = 0; line < 1900; line++)
                LogLine(
                  text: 'Section $section, line $line: compiling crate and checking its 2 MB log',
                  error: section == 15 && line == 900,
                  depth: 0,
                ),
            ],
            hasError: section == 15,
          ),
      ],
      firstError: 15,
      cut: false,
      url: 'https://github.com/octo/notes/actions/runs/301/job/7001',
    );
    await pumpShell(tester, backend: fake);
    final workspace = shellWorkspace(tester);
    final timer = FrameTimer();
    workspace.openRuns(localSection);
    await tester.pumpAndSettle();
    for (var round = 0; round < _rounds; round++) {
      // Each open is cold: the run's tab is left first, so its view is built afresh.
      await timer.worst(
        'Run log open',
        () async => workspace.openRun(localSection, 'octo/notes', 301, 'CI'),
      );
      await tester.pumpAndSettle();
      final at = tester.getCenter(find.byType(LogView));
      await timer.worst('Run log scroll', () async {
        await _wheel(tester, at, 1);
        await _wheel(tester, at, -1);
      });
      workspace.openRuns(localSection);
      await tester.pumpAndSettle();
    }

    _report('Run log on 2 MB', await timer.collect());
  }, timeout: const Timeout(Duration(minutes: 10)));

  // Over the in-memory GitHub: a pull's one file of 5,000 lines, loaded and scrolled.
  testWidgets('Pull request diff of 5,000 lines', (tester) async {
    final fake = FakeBackend();
    fake.github.pullFileList = [bigDiffFile('lib/huge.dart', 5000)];
    await pumpShell(tester, backend: fake);
    final workspace = shellWorkspace(tester);
    final timer = FrameTimer();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: PullFilesTab(workspace: workspace, pull: 'octo/notes#12', headSha: 'abc123'),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Load diff'));
    await tester.pumpAndSettle();

    final scroll = tester.state<ScrollableState>(find.byType(Scrollable).first).position;
    for (var round = 0; round < _rounds; round++) {
      await timer.worst('5,000-line diff scroll', () async {
        for (var step = 0; step < 30; step++) {
          scroll.jumpTo(scroll.pixels + (round.isEven ? 400 : -400));
          await tester.pump(_frame);
        }
      });
    }

    _report('Pull request diff of 5,000 lines', await timer.collect());
  }, timeout: const Timeout(Duration(minutes: 5)));

  // Over the in-memory GitHub: a repository of 3,000 files in 30 folders of 100.
  testWidgets('Code tree of 3,000 files', (tester) async {
    final fake = FakeBackend();
    fake.github.treeList = [
      const TreeEntry(path: 'README.md', kind: 'file', size: 120),
      for (var folder = 0; folder < 30; folder++) ...[
        TreeEntry(path: 'dir$folder', kind: 'dir'),
        for (var file = 0; file < 100; file++)
          TreeEntry(path: 'dir$folder/file$file.txt', kind: 'file', size: 100 + file),
      ],
    ];
    await pumpShell(tester, backend: fake);
    final workspace = shellWorkspace(tester);
    final timer = FrameTimer();
    for (var round = 0; round < _rounds; round++) {
      workspace.openIssues();
      await tester.pumpAndSettle();
      await timer.worst('Code tree of 3,000 files open', () async {
        workspace.openCode(localSection, CodeItem.files);
        await tester.pump(_frame);
        await tester.pumpAndSettle();
        // Opens the first folder in place, with its 100 rows.
        await tester.tap(find.text('dir0'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('dir0'));
        await tester.pumpAndSettle();
      });
    }

    _report('Code tree of 3,000 files', await timer.collect());
  }, timeout: const Timeout(Duration(minutes: 5)));
}
