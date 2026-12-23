// Calendar days as `YYYY-MM-DD` strings and times as `HH:MM` (docs/01 §7), ported from
// src/calendar/calendarDates.js. Day maths runs on UTC dates of the calendar fields alone, so
// no time zone or DST change shifts a day.
import '../rust/api/views.dart';

// Days a month grid shows: six weeks, so it keeps one height from month to month.
const monthGridDays = 42;
// Days the agenda lists, from its first.
const agendaDays = 30;

enum CalendarMode { month, week, agenda }

String _pad(int number, [int width = 2]) => number.toString().padLeft(width, '0');

DateTime dayToUtc(String day) {
  final parts = day.split('-').map(int.parse).toList();
  return DateTime.utc(parts[0], parts[1], parts[2]);
}

String dayOf(DateTime date) => '${_pad(date.year, 4)}-${_pad(date.month)}-${_pad(date.day)}';

// A real `YYYY-MM-DD` day, as vault-core reads it (so not `2026-02-30`).
bool isDay(String text) =>
    RegExp(r'^\d{4}-\d{2}-\d{2}$').hasMatch(text) && dayOf(dayToUtc(text)) == text;

// A real `HH:MM` or `H:MM` time of day, as vault-core reads it (so not `25:00` or `9:3`).
bool isTime(String text) {
  final match = RegExp(r'^(\d{1,2}):(\d{2})$').firstMatch(text);
  return match != null && int.parse(match[1]!) < 24 && int.parse(match[2]!) < 60;
}

// `time` as `HH:MM`, so `9:30` reads as `09:30`, the way vault-core pads it.
String paddedTime(String time) => time.padLeft(5, '0');

// Today on this device's own calendar.
String todayDay([DateTime? now]) {
  final local = now ?? DateTime.now();
  return dayOf(DateTime.utc(local.year, local.month, local.day));
}

String addDays(String day, int days) {
  final date = dayToUtc(day);
  return dayOf(DateTime.utc(date.year, date.month, date.day + days));
}

// The first of the month `months` after `day`'s.
String addMonths(String day, int months) {
  final date = dayToUtc(day);
  return dayOf(DateTime.utc(date.year, date.month + months));
}

// The same day of the month `months` after `day`'s, or the last day of a shorter month.
String shiftMonths(String day, int months) {
  final date = dayToUtc(day);
  final month = DateTime.utc(date.year, date.month + months);
  final length = DateTime.utc(month.year, month.month + 1, 0).day;
  return dayOf(DateTime.utc(month.year, month.month, date.day < length ? date.day : length));
}

// Days from `from` to `to`; negative when `to` comes first.
int daysBetween(String from, String to) =>
    (dayToUtc(to).difference(dayToUtc(from)).inHours / 24).round();

// 0 for Sunday to 6 for Saturday, as MaterialLocalizations counts the first day of the week.
int weekday(String day) => dayToUtc(day).weekday % 7;

bool sameMonth(String a, String b) => a.substring(0, 7) == b.substring(0, 7);

String startOfWeek(String day, int weekStart) =>
    addDays(day, -((weekday(day) - weekStart + 7) % 7));

List<String> daysFrom(String first, int count) => [
  for (var index = 0; index < count; index++) addDays(first, index),
];

// The month grid holding `day`: six weeks from the week its month starts in.
List<String> monthDays(String day, int weekStart) =>
    daysFrom(startOfWeek(addMonths(day, 0), weekStart), monthGridDays);

List<String> weekDays(String day, int weekStart) => daysFrom(startOfWeek(day, weekStart), 7);

// The days a view shows.
List<String> viewDays(CalendarMode mode, String day, int weekStart) => switch (mode) {
  CalendarMode.month => monthDays(day, weekStart),
  CalendarMode.week => weekDays(day, weekStart),
  CalendarMode.agenda => daysFrom(day, agendaDays),
};

// The day a step of `by` (-1 or 1) from `day` shows: a month, a week or 30 days.
String stepped(CalendarMode mode, String day, int by) => switch (mode) {
  CalendarMode.month => addMonths(day, by),
  CalendarMode.week => addDays(day, 7 * by),
  CalendarMode.agenda => addDays(day, agendaDays * by),
};

bool isMultiDay(CalendarEvent event) => event.end != event.date;

// Events on `day`: all-day and multi-day ones first, then by time.
List<CalendarEvent> eventsOn(List<CalendarEvent> events, String day) => [
  for (final event in events)
    if (event.date.compareTo(day) <= 0 && day.compareTo(event.end) <= 0) event,
]..sort((a, b) => (minutesOf(a.time) ?? -1).compareTo(minutesOf(b.time) ?? -1));

// Minutes after midnight of "HH:MM", or null.
int? minutesOf(String? time) {
  final parts = time?.split(':');
  if (parts == null || parts.length < 2) return null;
  final hours = int.tryParse(parts[0]);
  final minutes = int.tryParse(parts[1]);
  if (hours == null || minutes == null) return null;
  return (hours * 60 + minutes).clamp(0, 24 * 60);
}

// A timed event's place in a Week day column: its minutes, and which of `lanes` side-by-side
// lanes it takes among the events it overlaps.
class TimedSlot {
  const TimedSlot(this.event, this.start, this.end, this.lane, this.lanes);

  final CalendarEvent event;
  final int start;
  final int end;
  final int lane;
  final int lanes;
}

// Lays out one day's timed, single-day events: an hour long without an end time, at least
// 20 minutes tall, overlapping ones side by side.
List<TimedSlot> timedSlots(List<CalendarEvent> dayEvents) {
  final timed = <(CalendarEvent, int, int)>[
    for (final event in dayEvents)
      if (!isMultiDay(event) && minutesOf(event.time) != null)
        () {
          final start = minutesOf(event.time)!;
          final end = minutesOf(event.endTime) ?? start + 60;
          return (event, start, (end > start ? end : start + 60).clamp(start + 20, 24 * 60));
        }(),
  ]..sort((a, b) => a.$2 != b.$2 ? a.$2.compareTo(b.$2) : b.$3.compareTo(a.$3));
  final slots = <TimedSlot>[];
  // A cluster is a run of events each overlapping the run so far; its lanes are shared.
  var cluster = <(CalendarEvent, int, int, int)>[];
  var clusterEnd = -1;
  void close() {
    final lanes = cluster.fold(0, (most, each) => each.$4 + 1 > most ? each.$4 + 1 : most);
    slots.addAll([
      for (final each in cluster) TimedSlot(each.$1, each.$2, each.$3, each.$4, lanes),
    ]);
    cluster = [];
  }

  for (final (event, start, end) in timed) {
    if (start >= clusterEnd && cluster.isNotEmpty) close();
    final laneEnds = <int, int>{};
    for (final each in cluster) {
      laneEnds[each.$4] = (laneEnds[each.$4] ?? 0) > each.$3 ? laneEnds[each.$4]! : each.$3;
    }
    var lane = 0;
    while ((laneEnds[lane] ?? 0) > start) {
      lane++;
    }
    cluster.add((event, start, end, lane));
    if (end > clusterEnd) clusterEnd = end;
  }
  if (cluster.isNotEmpty) close();
  return slots;
}

List<CalendarTask> tasksOn(List<CalendarTask> tasks, String day) => [
  for (final task in tasks)
    if (task.date == day) task,
];
