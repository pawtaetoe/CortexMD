// The Calendar's state (docs/03 §4 item 9): which view and day show, what the index holds for
// them, and its changes (new events, moves, ticks) one after another. The last data stays
// shown until the next arrives; a move shows at once and goes back if its write fails.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../calendar/calendar_dates.dart';
import '../core/backend.dart';
import '../core/device_store.dart';
import '../rust/api/views.dart';
import 'calendar_list.dart';

// What the calendar shows for the days in view: the index's events and tasks, with moves
// and ticks made here laid over them until the next read.
@immutable
class CalendarData {
  const CalendarData({
    this.events = const [],
    this.tasks = const [],
    this.overdue = const [],
    this.loaded = false,
  });

  final List<CalendarEvent> events;
  final List<CalendarTask> tasks;
  final List<CalendarTask> overdue;
  // False until the first read lands, so nothing says "nothing planned" too early.
  final bool loaded;
}

String taskKey(CalendarTask task) => '${task.path}:${task.line}';

CalendarEvent _movedEvent(CalendarEvent event, String date) {
  final shift = daysBetween(event.date, date);
  return CalendarEvent(
    path: event.path,
    title: event.title,
    icon: event.icon,
    date: date,
    end: isMultiDay(event) ? addDays(event.end, shift) : date,
    time: event.time,
    endTime: event.endTime,
    calendar: event.calendar,
  );
}

CalendarTask _ticked(CalendarTask task, bool done, String rev) => CalendarTask(
  path: task.path,
  title: task.title,
  rev: rev,
  line: task.line,
  text: task.text,
  date: task.date,
  done: done,
);

class CalendarState {
  CalendarState(this._backend, {String Function()? today, DeviceStore? device})
    : _today = today ?? todayDay,
      list = CalendarList(_backend, device ?? MemoryDeviceStore()) {
    day.value = _today();
  }

  final Backend _backend;
  // The calendars, which of them show, and the one an event is made in by default.
  final CalendarList list;
  final String Function() _today;
  final mode = ValueNotifier<CalendarMode>(CalendarMode.month);
  // The day the view is anchored on: any day of the month or week shown, the agenda's first.
  final day = ValueNotifier<String>('');
  // The day the keyboard cursor is on.
  final cursor = ValueNotifier<String>('');
  final data = ValueNotifier<CalendarData>(const CalendarData());
  // Why the last change failed, above the grid; null when nothing did.
  final failure = ValueNotifier<String?>(null);
  // Whether some of the days in view are still being read, so their entries don't show yet.
  final reading = ValueNotifier<bool>(false);
  // The first and last day `data` was read for.
  (String, String)? _have;
  // The read failure last shown, so a good read clears it but not a move's or a tick's.
  String? _readFailure;
  // Changes run one after another.
  Future<void> _queue = Future.value();
  var _reading = 0;
  var _shown = false;
  // The locale's first day of the week, 0 for Sunday; the view sets it.
  var weekStart = 1;

  String get today => _today();

  // Whether the failure shown is a read's, which reading again can mend.
  bool get readFailed => failure.value != null && failure.value == _readFailure;

  // Whether events can be made and moved here; a read-only page's calendar can't.
  bool get canEdit => true;

  // What an entry is called in words, for a folder's calendar of pages.
  String get noun => 'event';

  @mustCallSuper
  void dispose() {
    mode.dispose();
    day.dispose();
    cursor.dispose();
    data.dispose();
    failure.dispose();
    reading.dispose();
    list.dispose();
  }

  // The view starts reading when it shows, and stops following changes when it goes.
  void attach() {
    _shown = true;
    if (cursor.value.isEmpty) cursor.value = day.value;
    unawaited(reload());
    unawaited(list.refresh());
  }

  void detach() => _shown = false;

  // Another app or a sync changed pages: read again while shown. The calendars are kept
  // current even when it isn't, for the page menu's Open as calendar.
  void changed() {
    list.refreshSoon();
    if (_shown) unawaited(reload());
  }

  void setMode(CalendarMode next) {
    if (mode.value == next) return;
    // The agenda starts on the cursor's day; the grids hold it.
    mode.value = next;
    day.value = cursor.value.isEmpty ? day.value : cursor.value;
    unawaited(reload());
  }

  void step(int by) => show(stepped(mode.value, day.value, by));

  void showToday() => show(today, cursor: today);

  // Shows the view holding `next`, the cursor there (or at `cursor`).
  void show(String next, {String? cursor}) {
    this.cursor.value = cursor ?? next;
    if (next == day.value) return;
    day.value = next;
    unawaited(reload());
  }

  // Moves the cursor to `next`, turning the view when it leaves it.
  void moveCursor(String next) {
    final shown = viewDays(mode.value, day.value, weekStart);
    cursor.value = next;
    if (mode.value == CalendarMode.month ? !sameMonth(next, day.value) : !shown.contains(next)) {
      day.value = next;
      unawaited(reload());
    }
  }

  // Reads the days in view; a newer read wins, and the last data shows until it lands.
  Future<void> reload() async {
    final turn = ++_reading;
    final days = viewDays(mode.value, day.value, weekStart);
    reading.value = !_has(days);
    try {
      final range = await _backend.calendar(days.first, days.last, today);
      if (turn != _reading) return;
      _have = (days.first, days.last);
      reading.value = false;
      data.value = CalendarData(
        events: range.events,
        tasks: range.tasks,
        overdue: range.overdue,
        loaded: true,
      );
      if (readFailed) failure.value = null;
    } on Object catch (error) {
      if (turn != _reading) return;
      reading.value = false;
      failure.value = _readFailure = 'Couldn’t read the calendar. ${failureWords(error)}';
    }
  }

  // Whether `data` was read for all of `days`.
  bool _has(List<String> days) {
    final have = _have;
    if (have == null) return false;
    return have.$1.compareTo(days.first) <= 0 && have.$2.compareTo(days.last) >= 0;
  }

  Future<T> _inTurn<T>(Future<T> Function() change) {
    final done = _queue.then((_) => change());
    _queue = done.then((_) {}, onError: (_) {});
    return done;
  }

  // Moves `event` to start on `date`, keeping its length: it shows there at once and goes
  // back, saying why, if the write fails. A one-day event loses any `end` key.
  Future<void> moveEvent(CalendarEvent event, String date) {
    final shift = daysBetween(event.date, date);
    if (shift == 0) return Future.value();
    final moved = _movedEvent(event, date);
    _replaceEvent(event, moved);
    failure.value = null;
    return _inTurn(() async {
      try {
        await _backend.editProperties(event.path, [
          PropertyEdit(key: 'date', valueJson: jsonEncode(date)),
          PropertyEdit(key: 'end', valueJson: isMultiDay(event) ? jsonEncode(moved.end) : null),
        ]);
      } on Object catch (error) {
        _replaceEvent(moved, event);
        failure.value = '“${event.title}” wasn’t moved. ${failureWords(error)}';
        return;
      }
      await reload();
    });
  }

  void _replaceEvent(CalendarEvent from, CalendarEvent to) {
    final now = data.value;
    data.value = CalendarData(
      events: [
        for (final event in now.events)
          if (event.path == from.path && event.date == from.date) to else event,
      ],
      tasks: now.tasks,
      overdue: now.overdue,
      loaded: now.loaded,
    );
  }

  // A new event page on `date`; its path. A failure throws, so the dialog stays with why.
  Future<String> createEvent({
    required String title,
    required String date,
    String? time,
    String? endTime,
    String? parent,
    required String side,
  }) => _inTurn(() async {
    final path = await _backend.createEvent(
      title: title,
      date: date,
      time: time,
      endTime: endTime,
      parent: parent,
      side: side,
    );
    await reload();
    return path;
  });

  // Ticks or unticks a dated task in the agenda, at the rev the index (or the last tick) gave.
  Future<void> tick(CalendarTask task, bool done) {
    failure.value = null;
    _replaceTask(task, _ticked(task, done, task.rev));
    return _inTurn(() async {
      try {
        final rev = await _backend.setTaskDone(task.path, task.rev, task.line, done);
        _replaceTask(task, _ticked(task, done, rev));
      } on Object catch (error) {
        _replaceTask(task, task);
        failure.value = 'Couldn’t tick “${task.text}”. ${failureWords(error)}';
      }
    });
  }

  void _replaceTask(CalendarTask from, CalendarTask to) {
    final now = data.value;
    List<CalendarTask> swap(List<CalendarTask> list) => [
      for (final task in list)
        if (taskKey(task) == taskKey(from)) to else task,
    ];
    data.value = CalendarData(
      events: now.events,
      tasks: swap(now.tasks),
      overdue: swap(now.overdue),
      loaded: now.loaded,
    );
  }
}
