// The Tasks view over fakes (docs/03 §4, Tasks): its groups and filters, ticks that redraw one
// row, New task, opening a page at a task's line, its empty states, and its render scope.
import 'dart:convert';

import 'package:cortexmd/src/ui/kit/app_checkbox.dart';
import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/editor/model/document.dart';
import 'package:cortexmd/src/rust/api/tasks.dart';
import 'package:cortexmd/src/state/day_clock.dart';
import 'package:cortexmd/src/state/tasks_state.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/tasks/tasks_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/tiptap.dart';

// A Wednesday; its week runs Monday the 7th to Sunday the 13th.
const _today = '2026-12-09';

// A label inside the Tasks view, apart from the sidebar's GitHub rows of the same name.
Finder _inTasks(String text) =>
    find.descendant(of: find.byType(TasksView), matching: find.text(text));

TasksState _state(FakeBackend fake) => TasksState(fake, today: () => _today)..weekStart = 1;

Future<FakeBackend> _openTasks(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = backend ?? (FakeBackend()..taskItems.addAll(sampleTasks()));
  await pumpShell(tester, backend: fake);
  await tester.tap(find.descendant(of: find.byType(Sidebar), matching: find.text('Tasks')));
  await tester.pumpAndSettle();
  return fake;
}

// The overdue task, whose key is `_overdue`, made due today and the tasks read again: its
// card moves from the Overdue column to the head of Today's, above the cards there.
const _overdue = 'Projects/Native app.md:4';

Future<void> _dueToday(FakeBackend fake, TasksState tasks) async {
  final at = fake.taskItems.indexWhere((task) => taskRowKey(task) == _overdue);
  final task = fake.taskItems[at];
  fake.taskItems[at] = taskItem(
    task.path,
    task.title,
    task.text,
    line: task.line,
    due: tasks.today,
    priority: task.priority,
  );
  await tasks.reload();
}

double _opacity(WidgetTester tester, Finder card) =>
    tester.widget<Opacity>(find.descendant(of: card, matching: find.byType(Opacity)).first).opacity;

// How far down a card shows from where it is laid out.
double _slide(WidgetTester tester, Finder card) => tester
    .widget<Transform>(find.descendant(of: card, matching: find.byType(Transform)).first)
    .transform
    .getTranslation()
    .y;

Finder _row(String text) => find.ancestor(of: find.text(text), matching: find.byType(TaskRow));

Finder _box(String text) => find.descendant(of: _row(text), matching: find.byType(AppCheckbox));

void main() {
  group('TasksState', () {
    test('groups tasks by when they are due, then done', () async {
      final fake = FakeBackend()..taskItems.addAll(sampleTasks(_today));
      final tasks = _state(fake);
      await tasks.reload();

      final loaded = tasks.shown.value as TasksLoaded;
      expect(loaded.groups[TaskGroup.overdue], ['Projects/Native app.md:4']);
      expect(loaded.groups[TaskGroup.today], ['Journal.md:6', 'Projects/Editor spike.md:9']);
      expect(loaded.groups[TaskGroup.week], ['Reading list.md:3']);
      expect(loaded.groups[TaskGroup.later], ['Projects.md:12']);
      expect(loaded.groups[TaskGroup.none], ['Journal.md:8', 'Projects.md:14']);
      expect(loaded.tags, ['editor', 'home']);
      expect(fake.taskReads.single.status, 'open');
    });

    test('a due choice asks the index for its days', () async {
      final fake = FakeBackend();
      final tasks = _state(fake);
      tasks.narrow(const TasksFilter(due: DueChoice.week));
      tasks.narrow(const TasksFilter(due: DueChoice.overdue, status: TaskStatusChoice.all));
      tasks.narrow(const TasksFilter(due: DueChoice.none, tag: 'home'));
      await tasks.reload();

      final [week, overdue, none, _] = fake.taskReads;
      expect((week.dueFrom, week.dueTo, week.noDue), (_today, '2026-12-13', false));
      expect((overdue.dueFrom, overdue.dueTo, overdue.status), (null, '2026-12-08', 'all'));
      expect((none.noDue, none.tag), (true, 'home'));
      expect(tasks.columns(), [TaskGroup.none]);
    });

    // Week start, today, and that week's last day.
    for (final (weekStart, today, weekEnd) in const [
      (0, '2026-12-06', '2026-12-12'),
      (0, '2026-12-12', '2026-12-12'),
      (1, '2026-12-07', '2026-12-13'),
      (1, '2026-12-13', '2026-12-13'),
      (6, '2026-12-05', '2026-12-11'),
      (6, '2026-12-11', '2026-12-11'),
      (1, '2026-12-31', '2027-01-03'),
      (0, '2027-01-02', '2027-01-02'),
      (6, '2026-12-26', '2027-01-01'),
    ]) {
      test('week start $weekStart on $today ends the week on $weekEnd', () async {
        final fake = FakeBackend();
        final tasks = TasksState(fake, today: () => today)..weekStart = weekStart;
        TaskGroup due(String day) => tasks.groupOf(taskItem('A.md', 'A', 'a', due: day));

        expect(due(addDays(today, -1)), TaskGroup.overdue);
        expect(due(today), TaskGroup.today);
        if (weekEnd != today) expect(due(addDays(today, 1)), TaskGroup.week);
        expect(due(weekEnd), weekEnd == today ? TaskGroup.today : TaskGroup.week);
        expect(due(addDays(weekEnd, 1)), TaskGroup.later);

        tasks.narrow(const TasksFilter(due: DueChoice.week));
        await tasks.reload();
        expect((fake.taskReads.first.dueFrom, fake.taskReads.first.dueTo), (today, weekEnd));
      });
    }

    test('a task due today moves to Overdue when the day changes', () async {
      var now = DateTime(2026, 3, 4, 23, 59);
      final clock = DayClock(now: () => now);
      addTearDown(clock.dispose);
      final fake = FakeBackend()..taskItems.add(taskItem('A.md', 'A', 'a', due: '2026-03-04'));
      final tasks = TasksState(fake, today: () => clock.day)..weekStart = 1;
      clock.addListener(tasks.changed);
      tasks.attach();
      await tasks.reload();
      expect((tasks.shown.value as TasksLoaded).groups[TaskGroup.today], ['A.md:1']);

      var heard = 0;
      clock.addListener(() => heard++);
      clock.check();
      expect(heard, 0);
      now = DateTime(2026, 3, 5, 0, 0, 1);
      clock.check();
      expect((heard, clock.day), (1, '2026-03-05'));
      await tasks.reload();
      expect((tasks.shown.value as TasksLoaded).groups[TaskGroup.overdue], ['A.md:1']);
    });

    test('ticks on one page follow each other with its newest rev', () async {
      final fake = FakeBackend()..taskItems.addAll(sampleTasks(_today));
      final tasks = _state(fake);
      await tasks.reload();

      await Future.wait([tasks.tick('Journal.md:6', true), tasks.tick('Journal.md:8', true)]);
      expect(fake.ticks, [('Journal.md', 'r1', 6, true), ('Journal.md', 'r1+', 8, true)]);
      expect(tasks.row('Journal.md:6').value.done, isTrue);
      expect(tasks.failure.value, isNull);
    });

    test('a tick that fails goes back and says why', () async {
      final fake = FakeBackend()..taskItems.addAll(sampleTasks(_today));
      final tasks = _state(fake);
      await tasks.reload();

      fake.failTick = 'The page changed on disk.';
      await tasks.tick('Journal.md:6', true);
      expect(tasks.row('Journal.md:6').value.done, isFalse);
      expect(tasks.failure.value, startsWith('Couldn’t tick “Call Mum about the weekend”.'));
    });

    test('a new task goes to today’s note and lists at once', () async {
      final fake = FakeBackend();
      final tasks = _state(fake);
      await tasks.reload();

      final path = await tasks.addTask('Buy milk', due: _today);
      expect(path, 'Inbox/2026-12-08.md');
      expect(fake.addedTasks, [('Buy milk', _today, null)]);
      final loaded = tasks.shown.value as TasksLoaded;
      expect(loaded.groups[TaskGroup.today], hasLength(1));
    });
  });

  test('taskLineAt finds the to-do line holding the words, skipping other lines', () {
    final document = EditorDocument.fromJson(
      doc([
        p('Call Mum about the weekend'),
        node('taskList', [
          node('taskItem', [p('Water the plants')], {'checked': true}),
          node('taskItem', [p('Call Mum about the weekend 📅 2026-12-09')], {'checked': false}),
        ]),
      ]),
    );
    expect(taskLineAt(document, 'Call Mum about the weekend'), 2);
    expect(taskLineAt(document, 'Water the plants'), 1);
    expect(taskLineAt(document, 'Feed the cat'), -1);
  });

  test('taskLineAt finds a line whose #task the list hides', () {
    final document = EditorDocument.fromJson(
      doc([
        node('taskList', [
          node('taskItem', [p('#task Call Mum #task')], {'checked': false}),
        ]),
      ]),
    );
    expect(taskLineAt(document, 'Call Mum'), 0);
  });

  test('taskLineAt finds a line with formatting and a page link by its words', () {
    final document = EditorDocument.fromJson({
      'type': 'doc',
      'content': [
        {
          'type': 'taskList',
          'content': [
            {
              'type': 'taskItem',
              'attrs': {'checked': false},
              'content': [
                {
                  'type': 'paragraph',
                  'content': [
                    {
                      'type': 'text',
                      'text': 'Licence plate',
                      'marks': [
                        {'type': 'bold'},
                      ],
                    },
                    {'type': 'text', 'text': ' from '},
                    {
                      'type': 'wikilink',
                      'attrs': {'target': 'Car', 'alias': 'the car'},
                    },
                  ],
                },
              ],
            },
          ],
        },
      ],
    });
    expect(taskLineAt(document, 'Licence plate from the car'), 0);
  });

  group('Tasks view', () {
    testWidgets('lists every open task in sections by when it is due', (tester) async {
      await _openTasks(tester);
      expect(find.byType(TaskRow), findsNWidgets(7));
      expect(find.bySemanticsLabel('Overdue, 1'), findsOneWidget);
      expect(find.bySemanticsLabel('Today, 2'), findsOneWidget);
      expect(find.bySemanticsLabel('No date, 2'), findsOneWidget);
      expect(find.text('High priority'), findsOneWidget);
    });

    testWidgets('the Board shows a column per due bucket', (tester) async {
      await _openTasks(tester);
      await tester.tap(_inTasks('Board'));
      await tester.pumpAndSettle();
      expect(shellWorkspace(tester).tasks.columns(), [
        TaskGroup.overdue,
        TaskGroup.today,
        TaskGroup.week,
        TaskGroup.later,
        TaskGroup.none,
      ]);
      for (final column in ['Overdue', 'Today', 'This week']) {
        expect(find.bySemanticsLabel(RegExp('^$column, ')), findsOneWidget, reason: column);
      }
      // The last columns scroll in from the right.
      await tester.drag(find.bySemanticsLabel(RegExp('^Today, ')), const Offset(-800, 0));
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel(RegExp('^No date, ')), findsOneWidget);
      expect(tester.takeException(), isNull);
    });

    testWidgets('a card that changes column fades in at its new one, once', (tester) async {
      final fake = await _openTasks(tester);
      await tester.tap(_inTasks('Board'));
      await tester.pumpAndSettle();
      final tasks = shellWorkspace(tester).tasks;
      final card = find.byKey(const ValueKey(_overdue));
      expect(_opacity(tester, card), 1);

      await _dueToday(fake, tasks);
      await tester.pump();
      expect(_opacity(tester, card), 0);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 60));
      expect(_opacity(tester, card), inExclusiveRange(0, 1));
      await tester.pumpAndSettle();
      expect(_opacity(tester, card), 1);

      // The same tasks read again are no change, so no second fade.
      await tasks.reload();
      await tester.pump();
      expect(_opacity(tester, card), 1);
    });

    testWidgets('the cards a card joins above slide down from where they showed', (tester) async {
      final fake = await _openTasks(tester);
      await tester.tap(_inTasks('Board'));
      await tester.pumpAndSettle();
      final tasks = shellWorkspace(tester).tasks;
      final below = find.byKey(const ValueKey('Journal.md:6'));
      expect(_slide(tester, below), 0);

      await _dueToday(fake, tasks);
      await tester.pump();
      await tester.pump();
      // It showed where the arriving card now is, one card's height higher.
      expect(_slide(tester, below), lessThan(0));
      expect(_opacity(tester, below), 1);
      await tester.pumpAndSettle();
      expect(_slide(tester, below), 0);
    });

    testWidgets('a tag filter keeps its tasks, and Show all tasks clears it', (tester) async {
      final fake = await _openTasks(tester);
      await tester.tap(find.text('Any tag'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('#home'));
      await tester.pumpAndSettle();
      expect(find.byType(TaskRow), findsNWidgets(2));
      expect(fake.taskReads.last.tag, 'home');

      shellWorkspace(tester).tasks.narrow(const TasksFilter(due: DueChoice.overdue, tag: 'home'));
      await tester.pumpAndSettle();
      expect(find.text('No tasks match these filters.'), findsOneWidget);
      await tester.tap(find.text('Show all tasks'));
      await tester.pumpAndSettle();
      expect(find.byType(TaskRow), findsNWidgets(7));
    });

    testWidgets('ticking a task saves it, and a failed tick goes back saying why', (tester) async {
      final fake = await _openTasks(tester);
      await tester.tap(_box('Call Mum about the weekend'));
      await tester.pumpAndSettle();
      expect(fake.ticks.single.$3, 6);
      expect(tester.widget<AppCheckbox>(_box('Call Mum about the weekend')).value, isTrue);

      fake.failTick = 'The page changed on disk.';
      await tester.tap(_box('Finish Middlemarch'));
      await tester.pumpAndSettle();
      expect(tester.widget<AppCheckbox>(_box('Finish Middlemarch')).value, isFalse);
      expect(find.textContaining('Couldn’t tick “Finish Middlemarch”.'), findsOneWidget);
    });

    testWidgets('New task adds to today’s note and offers to open it', (tester) async {
      final fake = await _openTasks(tester, backend: FakeBackend());
      await tester.tap(find.text('New task').first);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Add task'));
      await tester.pumpAndSettle();
      expect(find.text('Type the task first.'), findsOneWidget);

      final task = find.descendant(
        of: find.ancestor(of: find.text('Task'), matching: find.byType(SettingsField)),
        matching: find.byType(TextField),
      );
      await tester.enterText(task, 'Buy milk');
      await tester.tap(find.text('Add task'));
      await tester.pumpAndSettle();
      expect(fake.addedTasks, [('Buy milk', null, null)]);
      expect(find.textContaining('Added the task to'), findsOneWidget);
      expect(find.text('Buy milk'), findsOneWidget);
    });

    testWidgets('New task has no typed date, and a picked due day is saved', (tester) async {
      final fake = await _openTasks(tester, backend: FakeBackend());
      await tester.tap(find.text('New task').first);
      await tester.pumpAndSettle();

      final panel = find.byType(PanelCard);
      // The task is the only text field; the due day is picked.
      expect(find.descendant(of: panel, matching: find.byType(TextField)), findsOneWidget);
      expect(find.text('No due date'), findsOneWidget);
      expect(find.text('YYYY-MM-DD'), findsNothing);

      await tester.enterText(
        find.descendant(of: panel, matching: find.byType(TextField)),
        'Buy milk',
      );
      await tester.tap(find.bySemanticsLabel('Due: empty. Change Due'));
      await tester.pumpAndSettle();
      // The 15th, or the 16th when today is the 15th, of the month the picker opens on.
      final today = todayDay();
      final picked = '${today.substring(0, 8)}${today.endsWith('-15') ? '16' : '15'}';
      await tester.tap(find.text(picked.substring(8)));
      await tester.pumpAndSettle();
      expect(find.text('No due date'), findsNothing);
      expect(find.bySemanticsLabel('Clear Due'), findsOneWidget);

      await tester.tap(find.text('Add task'));
      await tester.pumpAndSettle();
      expect(fake.addedTasks, [('Buy milk', picked, null)]);
    });

    testWidgets('a picked due day can be taken off again', (tester) async {
      final fake = await _openTasks(tester, backend: FakeBackend());
      await tester.tap(find.text('New task').first);
      await tester.pumpAndSettle();
      await tester.tap(find.bySemanticsLabel('Due: empty. Change Due'));
      await tester.pumpAndSettle();
      // Under the Due field in a short window, the picker scrolls to its foot.
      await tester.ensureVisible(find.text('Today'));
      await tester.tap(find.text('Today'));
      await tester.pumpAndSettle();

      await tester.tap(find.bySemanticsLabel('Clear Due'));
      await tester.pumpAndSettle();
      expect(find.text('No due date'), findsOneWidget);
      await tester.enterText(
        find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField)),
        'Buy milk',
      );
      await tester.tap(find.text('Add task'));
      await tester.pumpAndSettle();
      expect(fake.addedTasks, [('Buy milk', null, null)]);
    });

    testWidgets('a task opens its page at its line', (tester) async {
      final fake = FakeBackend(
        bodies: {
          'Journal.md': jsonEncode(
            doc([
              p('Morning pages'),
              node('taskList', [
                node('taskItem', [p('Call Mum about the weekend')], {'checked': false}),
              ]),
            ]),
          ),
        },
      )..taskItems.addAll(sampleTasks());
      await _openTasks(tester, backend: fake);
      await tester.tap(find.text('Call Mum about the weekend'));
      await tester.pumpAndSettle();

      final workspace = shellWorkspace(tester);
      expect(workspace.tabs.currentPath.value, 'Journal.md');
      expect(workspace.pages.reveal.value, isNull);
      expect(find.byType(TasksView), findsNothing);
    });

    testWidgets('with no tasks it says how to make one', (tester) async {
      await _openTasks(tester, backend: FakeBackend());
      expect(
        find.text(
          'Nothing to do yet. Add a task here, or give a to-do line in a page a date, a '
          'priority or a #tag. To-do lines without one stay on their page.',
        ),
        findsOneWidget,
      );
      expect(find.text('New task'), findsNWidgets(2));
    });
  });

  group('render scope', () {
    testWidgets('ticking a task rebuilds its row alone', (tester) async {
      await _openTasks(tester);
      final counts = BuildCounts()..start();
      await tester.tap(_box('Call Mum about the weekend'));
      await tester.pumpAndSettle();
      expect(counts.of(ValueListenableBuilder<TaskItem>), 1);
      expect(counts.of(AppCheckbox), 1);
      expect(counts.of(TaskRow), 0);
      expect(counts.of(TasksListing), 0);
      expect(counts.of(Sidebar), 0);
    });
  });
}
