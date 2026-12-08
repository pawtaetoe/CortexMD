// The Tasks view's state (docs/03 §4, Tasks): its filters, the task lines vault-core's index
// holds for them grouped by when they're due, and ticks one after another. Each row is its
// own listenable, so a tick redraws that row alone (docs/05 §6).
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../calendar/calendar_dates.dart';
import '../core/backend.dart';
import '../rust/api/tasks.dart';

enum TasksLayout { list, board }

// Which tasks by their box: open, done or both.
enum TaskStatusChoice { open, done, all }

// Which tasks by their due day, from the device's today.
enum DueChoice { any, overdue, today, week, none }

// Where a task sits in the List's sections and the Board's columns.
enum TaskGroup { overdue, today, week, later, none, done }

@immutable
class TasksFilter {
  const TasksFilter({
    this.status = TaskStatusChoice.open,
    this.due = DueChoice.any,
    this.page,
    this.tag,
  });

  final TaskStatusChoice status;
  final DueChoice due;
  // A page's path, and a tag without its `#`.
  final String? page;
  final String? tag;

  bool get narrowed => due != DueChoice.any || page != null || tag != null;

  TasksFilter copyWith({
    TaskStatusChoice? status,
    DueChoice? due,
    String? Function()? page,
    String? Function()? tag,
  }) => TasksFilter(
    status: status ?? this.status,
    due: due ?? this.due,
    page: page == null ? this.page : page(),
    tag: tag == null ? this.tag : tag(),
  );

  @override
  bool operator ==(Object other) =>
      other is TasksFilter &&
      other.status == status &&
      other.due == due &&
      other.page == page &&
      other.tag == tag;

  @override
  int get hashCode => Object.hash(status, due, page, tag);
}

// What the listing shows.
@immutable
sealed class TasksShown {
  const TasksShown();
}

class TasksReading extends TasksShown {
  const TasksReading();
}

class TasksFailed extends TasksShown {
  const TasksFailed(this.words);

  final String words;
}

// Row keys by group, in the index's order; `pages` (path to title) and `tags` for the
// filter menus; `more` when the index holds more than the view lists.
class TasksLoaded extends TasksShown {
  const TasksLoaded({
    required this.groups,
    required this.pages,
    required this.tags,
    required this.more,
  });

  final Map<TaskGroup, List<String>> groups;
  final Map<String, String> pages;
  final List<String> tags;
  final bool more;

  bool get isEmpty => groups.values.every((keys) => keys.isEmpty);
}

String taskRowKey(TaskItem task) => '${task.path}:${task.line}';

TaskItem _ticked(TaskItem task, bool done) => TaskItem(
  path: task.path,
  title: task.title,
  icon: task.icon,
  rev: task.rev,
  line: task.line,
  text: task.text,
  done: done,
  due: task.due,
  scheduled: task.scheduled,
  start: task.start,
  priority: task.priority,
  tags: task.tags,
);

class TasksState {
  TasksState(this._backend, {String Function()? today}) : _today = today ?? todayDay;

  final Backend _backend;
  final String Function() _today;
  final layout = ValueNotifier<TasksLayout>(TasksLayout.list);
  final filter = ValueNotifier<TasksFilter>(const TasksFilter());
  final shown = ValueNotifier<TasksShown>(const TasksReading());
  // Why the last tick failed, above the listing; null when none did.
  final failure = ValueNotifier<String?>(null);
  final _rows = <String, ValueNotifier<TaskItem>>{};
  // Each page's rev as last read or written, so ticks on one page follow each other.
  final _revs = <String, String>{};
  Future<void> _queue = Future.value();
  var _reading = 0;
  var _shown = false;
  // The locale's first day of the week, 0 for Sunday; the view sets it.
  var weekStart = 1;

  String get today => _today();

  ValueListenable<TaskItem> row(String key) => _rows[key]!;

  void dispose() {
    layout.dispose();
    filter.dispose();
    shown.dispose();
    failure.dispose();
    for (final row in _rows.values) {
      row.dispose();
    }
  }

  void attach() {
    _shown = true;
    unawaited(reload());
  }

  void detach() => _shown = false;

  // Another app, a sync or an agent changed pages: read again while shown.
  void changed() {
    if (_shown) unawaited(reload());
  }

  void showLayout(TasksLayout next) => layout.value = next;

  void narrow(TasksFilter next) {
    if (next == filter.value) return;
    filter.value = next;
    unawaited(reload());
  }

  String get _weekEnd => weekDays(today, weekStart).last;

  TaskFilter _query(TasksFilter chosen) {
    final now = today;
    final (from, to) = switch (chosen.due) {
      DueChoice.any || DueChoice.none => (null, null),
      DueChoice.overdue => (null, addDays(now, -1)),
      DueChoice.today => (now, now),
      DueChoice.week => (now, _weekEnd),
    };
    return TaskFilter(
      status: chosen.status.name,
      dueFrom: from,
      dueTo: to,
      noDue: chosen.due == DueChoice.none,
      page: chosen.page,
      tag: chosen.tag,
    );
  }

  TaskGroup groupOf(TaskItem task) {
    final due = task.due;
    if (task.done) return TaskGroup.done;
    if (due == null) return TaskGroup.none;
    final now = today;
    if (due.compareTo(now) < 0) return TaskGroup.overdue;
    if (due == now) return TaskGroup.today;
    if (due.compareTo(_weekEnd) <= 0) return TaskGroup.week;
    return TaskGroup.later;
  }

  // The Board's columns for the filters now: the groups its tasks can fall in.
  List<TaskGroup> columns() {
    final chosen = filter.value;
    final open = switch (chosen.due) {
      DueChoice.any => const [
        TaskGroup.overdue,
        TaskGroup.today,
        TaskGroup.week,
        TaskGroup.later,
        TaskGroup.none,
      ],
      DueChoice.overdue => const [TaskGroup.overdue],
      DueChoice.today => const [TaskGroup.today],
      DueChoice.week => const [TaskGroup.today, TaskGroup.week],
      DueChoice.none => const [TaskGroup.none],
    };
    return switch (chosen.status) {
      TaskStatusChoice.open => open,
      TaskStatusChoice.done => const [TaskGroup.done],
      TaskStatusChoice.all => [...open, TaskGroup.done],
    };
  }

  // Reads the tasks for the filters now; a newer read wins, and the last list shows until
  // it lands.
  Future<void> reload() async {
    final reading = ++_reading;
    final chosen = filter.value;
    try {
      final listed = await _backend.listTasks(_query(chosen));
      if (reading != _reading) return;
      shown.value = _loaded(listed, chosen);
    } on Object catch (error) {
      if (reading == _reading) shown.value = TasksFailed(failureWords(error));
    }
  }

  TasksLoaded _loaded(TaskList listed, TasksFilter chosen) {
    final groups = {for (final group in TaskGroup.values) group: <String>[]};
    final pages = <String, String>{};
    final tags = <String>{?chosen.tag};
    _revs.clear();
    for (final task in listed.tasks) {
      final key = taskRowKey(task);
      final kept = _rows[key];
      if (kept == null) {
        _rows[key] = ValueNotifier(task);
      } else {
        kept.value = task;
      }
      _revs[task.path] = task.rev;
      groups[groupOf(task)]!.add(key);
      pages[task.path] = task.title;
      tags.addAll(task.tags);
    }
    final page = chosen.page;
    if (page != null) pages.putIfAbsent(page, () => page);
    return TasksLoaded(
      groups: groups,
      pages: pages,
      tags: tags.toList()..sort(),
      more: listed.more,
    );
  }

  Future<T> _inTurn<T>(Future<T> Function() change) {
    final done = _queue.then((_) => change());
    _queue = done.then((_) {}, onError: (_) {});
    return done;
  }

  // Ticks or unticks a task: its row shows it at once and goes back, saying why, if the
  // write fails. It stays where it is until the next read.
  Future<void> tick(String key, bool done) {
    final row = _rows[key]!;
    final before = row.value;
    if (before.done == done) return Future.value();
    failure.value = null;
    row.value = _ticked(before, done);
    return _inTurn(() async {
      final path = before.path;
      try {
        _revs[path] = await _backend.setTaskDone(
          path,
          _revs[path] ?? before.rev,
          before.line,
          done,
        );
      } on Object catch (error) {
        row.value = before;
        failure.value = 'Couldn’t tick “${before.text}”. ${failureWords(error)}';
      }
    });
  }

  // A new task at the end of `page`, or of today's note; its page's path. A failure throws,
  // so the dialog stays with why.
  Future<String> addTask(String text, {String? due, String? page}) => _inTurn(() async {
    final path = await _backend.addTask(text, due: due, page: page);
    await reload();
    return path;
  });
}
