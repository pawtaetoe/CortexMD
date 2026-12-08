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

// A real `HH:MM` time of day (so not `25:00`).
bool isTime(String text) =>
    RegExp(r'^\d{2}:\d{2}$').hasMatch(text) &&
    int.parse(text.substring(0, 2)) < 24 &&
    int.parse(text.substring(3)) < 60;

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
]..sort((a, b) => (a.time ?? '').compareTo(b.time ?? ''));

List<CalendarTask> tasksOn(List<CalendarTask> tasks, String day) => [
  for (final task in tasks)
    if (task.date == day) task,
];
