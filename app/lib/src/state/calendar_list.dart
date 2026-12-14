// The calendars the Calendar draws (docs/06 §10, shared calendars): every calendar page on
// every open side, plus the built-in My events. Which are hidden and which an event was last
// made in are per vault and per device, kept like pins and never synced.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/device_store.dart';
import '../rust/api/app.dart';
import '../rust/api/views.dart';
import 'page_paths.dart';

class CalendarList {
  CalendarList(this._backend, this._store);

  // Stands for My events, the dated pages outside any calendar page, where a calendar's
  // path would go.
  static const myEvents = 'my-events';

  final Backend _backend;
  final DeviceStore _store;
  var _root = '';
  var _reading = 0;
  Timer? _soon;

  // The calendar pages as last read, by side then path.
  final calendars = ValueNotifier<List<CalendarInfo>>(const []);
  // The hidden calendars' paths, `myEvents` among them.
  final hidden = ValueNotifier<Set<String>>(const {});
  // Bumped whenever the set of calendars drawn changes, so a view can crossfade to it.
  var shownRev = 0;
  // Why the last read failed, for the panel; null when it didn't.
  final failure = ValueNotifier<String?>(null);
  String? _lastUsed;

  Listenable get changes => Listenable.merge([calendars, hidden]);

  String get _hiddenKey => 'calendars-hidden:$_root';

  String get _usedKey => 'calendars-last:$_root';

  void dispose() {
    _soon?.cancel();
    calendars.dispose();
    hidden.dispose();
    failure.dispose();
  }

  // Reads what the vault at `root` keeps. A hidden calendar no longer listed stays kept,
  // only unseen, as a pin does.
  void load(String? root) {
    _root = root ?? '';
    final kept = _store.read(_hiddenKey);
    hidden.value = kept is List ? kept.whereType<String>().toSet() : const {};
    final used = _store.read(_usedKey);
    _lastUsed = used is String ? used : null;
    shownRev++;
  }

  CalendarInfo? infoOf(String path) =>
      calendars.value.where((each) => each.path == path).firstOrNull;

  // The name a calendar's tab and menus give it.
  String titleOf(String key) => key == myEvents ? 'My events' : infoOf(key)?.title ?? 'Untitled';

  // The swatch of the calendar an event names (null for My events), or null for stone.
  String? colourOf(String? calendar) => calendar == null ? null : infoOf(calendar)?.color;

  bool isShown(String key) => !hidden.value.contains(key);

  // The events a view draws: all of one calendar when `only` names it, else those of every
  // calendar not hidden.
  List<CalendarEvent> shown(List<CalendarEvent> events, {String? only}) {
    if (only != null) {
      return [
        for (final event in events)
          if ((event.calendar ?? myEvents) == only) event,
      ];
    }
    final off = hidden.value;
    if (off.isEmpty) return events;
    return [
      for (final event in events)
        if (!off.contains(event.calendar ?? myEvents)) event,
    ];
  }

  // Shows or hides a calendar, keeping it on this device.
  void toggle(String key) {
    final next = {...hidden.value};
    if (!next.remove(key)) next.add(key);
    shownRev++;
    hidden.value = next;
    _store.write(_hiddenKey, next.toList());
  }

  // The calendars an event can be made in: those the user may add to.
  List<CalendarInfo> get writable => [
    for (final each in calendars.value)
      if (each.level == CalendarLevel.owner || each.level == CalendarLevel.edit) each,
  ];

  // Where a new event goes by default: the last calendar one was made in, if the user can
  // still add to it.
  String get lastUsed {
    final used = _lastUsed;
    if (used == null || used == myEvents) return myEvents;
    return writable.any((each) => each.path == used) ? used : myEvents;
  }

  void used(String key) {
    _lastUsed = key;
    _store.write(_usedKey, key);
  }

  // Reads the calendars; a newer read wins, and the last list stays if this one fails.
  Future<void> refresh() async {
    final reading = ++_reading;
    try {
      final read = await _backend.calendars();
      if (reading != _reading) return;
      failure.value = null;
      if (!listEquals(read, calendars.value)) calendars.value = read;
    } on Object catch (error) {
      if (reading != _reading) return;
      failure.value = 'Couldn’t read the calendars. ${failureWords(error)}';
    }
  }

  // A burst of vault changes reads the calendars once.
  void refreshSoon() {
    _soon?.cancel();
    _soon = Timer(const Duration(milliseconds: 400), () => unawaited(refresh()));
  }

  // A new calendar page; its path. A failure throws, so the dialog stays with why.
  Future<String> create({
    required String title,
    required String color,
    required String side,
  }) async {
    final path = await _backend.createCalendar(title: title, color: color, side: side);
    await refresh();
    return path;
  }

  // The swatch shows at once and goes back if the write fails; the failure throws.
  Future<void> setColour(CalendarInfo calendar, String color) async {
    if (calendar.color == color) return;
    void paint(String? to) => calendars.value = [
      for (final each in calendars.value)
        if (each.path == calendar.path) _coloured(each, to) else each,
    ];
    paint(color);
    try {
      await _backend.editProperties(calendar.path, [
        PropertyEdit(key: 'color', valueJson: jsonEncode(color)),
      ]);
    } on Object {
      paint(calendar.color);
      rethrow;
    }
  }

  // Hidden calendars follow their pages' moves.
  void followMoves(List<MovedPage> moves) {
    final moved = {
      for (final path in hidden.value) path == myEvents ? path : movedPath(path, moves),
    };
    if (!setEquals(moved, hidden.value)) {
      hidden.value = moved;
      _store.write(_hiddenKey, moved.toList());
    }
    final used = _lastUsed;
    if (used != null && used != myEvents) _lastUsed = movedPath(used, moves);
    unawaited(refresh());
  }
}

CalendarInfo _coloured(CalendarInfo each, String? color) => CalendarInfo(
  path: each.path,
  title: each.title,
  icon: each.icon,
  color: color,
  side: each.side,
  shared: each.shared,
  level: each.level,
);
