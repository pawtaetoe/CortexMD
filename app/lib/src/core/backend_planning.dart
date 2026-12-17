part of 'backend.dart';

// Planning: the calendar, events, dated tasks and calendar pages.
abstract interface class PlanningBackend {
  // Events and dated tasks from `from` to `to` (`YYYY-MM-DD`), and those overdue on `today`.
  Future<CalendarRange> calendar(String from, String to, String today);

  // Ticks a task line on its page still at `rev`; the page's new rev.
  Future<String> setTaskDone(String path, String rev, int line, bool done);

  // Task lines on every open side matching `filter`, open first by due day, undated last.
  Future<TaskList> listTasks(TaskFilter filter);

  // A new open task at the end of `page`, or of today's note when null; the page's path.
  Future<String> addTask(String text, {String? due, String? page});

  // A new event page, its dates written with it; its path.
  Future<String> createEvent({
    required String title,
    required String date,
    String? time,
    String? endTime,
    String? parent,
    required String side,
  });

  // Every calendar page on every open side, with its colour, side, sharing and level.
  Future<List<CalendarInfo>> calendars();

  // A new calendar page in swatch `color`, inside `parent` or at the top of `side`; its path.
  Future<String> createCalendar({
    required String title,
    required String color,
    required String side,
    String? parent,
  });

  // The newest changes to a page and the pages below it; NOT_SYNCED for a Local page.
  Future<List<SpaceChange>> calendarChanges(String path, {String? before});
}

mixin _RustPlanning implements Backend {
  CortexApp get _app;

  @override
  Future<CalendarRange> calendar(String from, String to, String today) =>
      _app.calendar(from: from, to: to, today: today);

  @override
  Future<String> setTaskDone(String path, String rev, int line, bool done) =>
      _app.setTaskDone(path: path, rev: rev, line: line, done: done);

  @override
  Future<TaskList> listTasks(TaskFilter filter) => _app.tasks(filter: filter);

  @override
  Future<String> addTask(String text, {String? due, String? page}) =>
      _app.addTask(text: text, due: due, page: page);

  @override
  Future<String> createEvent({
    required String title,
    required String date,
    String? time,
    String? endTime,
    String? parent,
    required String side,
  }) => _app.createEvent(
    title: title,
    date: date,
    time: time,
    endTime: endTime,
    parent: parent,
    side: side,
  );

  @override
  Future<List<CalendarInfo>> calendars() => _app.calendars();

  @override
  Future<String> createCalendar({
    required String title,
    required String color,
    required String side,
    String? parent,
  }) => _app.createCalendar(title: title, color: color, side: side, parent: parent);

  @override
  Future<List<SpaceChange>> calendarChanges(String path, {String? before}) =>
      _app.calendarChanges(path: path, before: before);
}
