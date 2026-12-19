// A page's sub-pages on the Calendar's own views (docs/03 §4 item 3): each sits on the day its
// date property names, `end` makes it span days, and a page without the day waits in "No
// date". The view's `date` names the date property, else the first one the pages have. A
// move or a new page goes through the folder's property edits, so a read-only page's can't.
import 'package:flutter/foundation.dart';

import '../calendar/calendar_dates.dart';
import '../folder/folder_rows.dart';
import '../folder/property_types.dart';
import '../rust/api/saved_views.dart';
import '../rust/api/views.dart';
import 'calendar_state.dart';
import 'folder_state.dart';

// The property most pages carry their day in; it alone has an End date and a Time.
const dateKey = 'date';

// The keys pages have days in, the date property first, then by name: each whose every value
// is a `YYYY-MM-DD` day (the End date is no start), and each of the page's own Date properties
// a page has a day for. The date property stands in when no page has a day. The page's other
// Date properties follow, offered before any page has them; its other types never are.
List<String> dateKeys(List<FolderRow> rows, [List<PropertyDefinition> defined = const []]) {
  final typed = {for (final each in defined) each.name: each.type == PropertyType.date};
  final days = <String, bool>{};
  for (final row in rows) {
    for (final MapEntry(:key, :value) in row.properties.entries) {
      if (key == 'end' || value == null || typed[key] == false) continue;
      final day = isDayValue(value);
      // A Date property counts once a page has a day for it, whatever the others hold.
      days[key] = typed[key] == true ? day || (days[key] ?? false) : (days[key] ?? true) && day;
    }
  }
  final found = {
    for (final MapEntry(:key, value: all) in days.entries)
      if (all) key,
  };
  return [
    ...orderColumns(found.isEmpty ? {dateKey} : found),
    ...orderColumns({
      for (final MapEntry(:key, value: isDate) in typed.entries)
        if (isDate && !found.contains(key)) key,
    }),
  ];
}

// The date property shown: the view's own `chosen` while it is one, else the first.
String dateKeyOf(
  List<FolderRow> rows,
  String? chosen, [
  List<PropertyDefinition> defined = const [],
]) {
  final keys = dateKeys(rows, defined);
  return chosen != null && keys.contains(chosen) ? chosen : keys.first;
}

class FolderCalendar extends CalendarState {
  FolderCalendar(super.backend, this.folder, {required this.editable, super.today}) {
    cursor.value = day.value;
    folder.rows.addListener(_place);
    folder.view.addListener(_place);
    folder.definitions.addListener(_place);
    _place();
  }

  final FolderState folder;
  final bool editable;
  // The pages without a day for the date property, in the view's order.
  final noDate = ValueNotifier<List<FolderRow>>(const []);

  @override
  bool get canEdit => editable;

  @override
  String get noun => 'page';

  String get property =>
      dateKeyOf(folder.rows.value, folder.view.value.date, folder.definitions.value);

  @override
  void dispose() {
    folder.rows.removeListener(_place);
    folder.view.removeListener(_place);
    folder.definitions.removeListener(_place);
    noDate.dispose();
    super.dispose();
  }

  // The pages are the folder's already, so a change of day or view has nothing to read.
  @override
  Future<void> reload() async {}

  void _place() {
    final key = property;
    final events = <CalendarEvent>[];
    final undated = <FolderRow>[];
    for (final row in folder.rows.value) {
      final event = _eventOf(row, key);
      event == null ? undated.add(row) : events.add(event);
    }
    data.value = CalendarData(events: events, loaded: true);
    noDate.value = undated;
  }

  CalendarEvent? _eventOf(FolderRow row, String key) {
    final start = row.properties[key];
    if (start is! String || !isDay(start)) return null;
    // The End date and Time belong to the date property alone.
    String? own(bool Function(String) valid, String name) {
      final value = key == dateKey ? row.properties[name] : null;
      return value is String && valid(value) ? value : null;
    }

    final end = own(isDay, 'end');
    final time = own(isTime, 'time');
    final endTime = own(isTime, 'end_time');
    return CalendarEvent(
      path: row.path,
      title: row.title.isEmpty ? 'Untitled' : row.title,
      icon: row.icon,
      date: start,
      end: end != null && end.compareTo(start) > 0 ? end : start,
      time: time == null ? null : paddedTime(time),
      endTime: endTime == null ? null : paddedTime(endTime),
    );
  }

  // Moves `event` to start on `date`, keeping its length. A page from "No date" has no day
  // yet, so its `date` is empty and it only takes one.
  @override
  Future<void> moveEvent(CalendarEvent event, String date) {
    final row = folder.rows.value.where((each) => each.path == event.path).firstOrNull;
    if (!editable || row == null || event.date == date) return Future.value();
    final key = property;
    final spans = event.date.isNotEmpty && isMultiDay(event) && key == dateKey;
    return folder.editAll(row, {
      key: date,
      if (spans) 'end': addDays(event.end, daysBetween(event.date, date)),
    });
  }

  // `row` as a page waiting for a day, to be dropped on one.
  CalendarEvent undated(FolderRow row) => CalendarEvent(
    path: row.path,
    title: row.title.isEmpty ? 'Untitled' : row.title,
    icon: row.icon,
    date: '',
    end: '',
  );

  // The properties a new page starts with to sit on `day` (at `time`).
  Map<String, Object?> startingOn(String day, {String? time}) => {
    property: day,
    if (time != null && property == dateKey) 'time': time,
  };
}
