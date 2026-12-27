// New event (docs/03 §4 item 9): a page on the chosen day, with a time and end time when
// given. It goes where New page would put it. The dialog stays, saying why, if it fails.
import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../core/backend.dart';
import '../../state/calendar_list.dart';
import '../../state/calendar_state.dart';
import '../../state/workspace.dart';
import '../kit/menu_button.dart';
import '../page/property_fields.dart';
import '../kit/popup.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';

// The new event's path and title, or null when cancelled. `into` is the calendar the picker
// starts at (a calendar's path, or `CalendarList.myEvents`), else the last one used. `time` is
// the start time it opens with (`HH:MM`), from a slot clicked in the week.
Future<(String, String)?> showNewEvent(
  BuildContext context, {
  required String day,
  required CalendarState calendar,
  required Workspace workspace,
  String? into,
  String? time,
}) => showPanel<(String, String)>(
  context,
  (context) =>
      _NewEvent(day: day, calendar: calendar, side: workspace.defaultSide, into: into, time: time),
);

// New event, then says it was made, with a way to open it.
Future<void> addEvent(
  BuildContext context,
  Workspace workspace, {
  required String day,
  String? into,
  String? time,
}) async {
  final made = await showNewEvent(
    context,
    day: day,
    calendar: workspace.calendar,
    workspace: workspace,
    into: into,
    time: time,
  );
  if (made == null || !context.mounted) return;
  final (path, title) = made;
  workspace.notices.say(
    'Made the event $title.',
    actionLabel: 'Open',
    action: () => workspace.openPage(path, title),
  );
}

class _NewEvent extends StatefulWidget {
  const _NewEvent({
    required this.day,
    required this.calendar,
    required this.side,
    this.into,
    this.time,
  });

  final String day;
  final CalendarState calendar;
  final String side;
  final String? into;
  final String? time;

  @override
  State<_NewEvent> createState() => _NewEventState();
}

class _NewEventState extends State<_NewEvent> {
  final _title = TextEditingController();
  // Picked, so always a real `YYYY-MM-DD`; the times `HH:MM`, or '' for none.
  late var _date = widget.day;
  late var _time = widget.time ?? '';
  var _endTime = '';
  var _busy = false;
  String? _failure;
  var _typed = '';
  // The calendar the event goes in: a calendar's path, or My events'.
  late var _into = _start();

  // `into` when it can be added to, else the last calendar used.
  String _start() {
    final list = widget.calendar.list;
    final into = widget.into;
    final open = into == CalendarList.myEvents || list.writable.any((each) => each.path == into);
    return open ? into! : list.lastUsed;
  }

  @override
  void initState() {
    super.initState();
    _title.addListener(_titleChanged);
  }

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  // A new title answers "Give the event a title.", so the line goes.
  void _titleChanged() {
    if (_title.text == _typed) return;
    _typed = _title.text;
    if (_failure != null) setState(() => _failure = null);
  }

  // As does any other field's new value.
  void _change(VoidCallback set) => setState(() {
    set();
    _failure = null;
  });

  // Why the fields can't make an event, or null when they can.
  String? _invalid() {
    if (_title.text.trim().isEmpty) return 'Give the event a title.';
    if (_endTime.isNotEmpty && _time.isEmpty) return 'Add a start time before an end time.';
    // By minutes, as text puts `9:30` after `10:00`.
    if (_endTime.isNotEmpty && (minutesOf(_endTime) ?? 0) <= (minutesOf(_time) ?? 0)) {
      return 'The end time must be after the start.';
    }
    return null;
  }

  Future<void> _create() async {
    final invalid = _invalid();
    if (invalid != null) {
      setState(() => _failure = invalid);
      return;
    }
    setState(() {
      _busy = true;
      _failure = null;
    });
    final title = _title.text.trim();
    final list = widget.calendar.list;
    final target = list.infoOf(_into);
    try {
      final path = await widget.calendar.createEvent(
        title: title,
        date: _date,
        time: _time.isEmpty ? null : _time,
        endTime: _endTime.isEmpty ? null : _endTime,
        parent: target?.path,
        side: target?.side ?? widget.side,
      );
      list.used(_into);
      // An event in a hidden calendar would vanish as it is made.
      if (!list.isShown(_into)) list.toggle(_into);
      if (mounted && panelOpen(context)) Navigator.of(context).pop((path, title));
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _busy = false;
          _failure = 'Couldn’t make the event. ${failureWords(error)}';
        });
      }
    }
  }

  // The calendars an event can go in: My events and those the user may add to; a view-only
  // or comment-only calendar isn't offered.
  List<(String, String, CalendarTone)> _offered(Palette palette) => [
    (CalendarList.myEvents, 'My events', palette.calendarTone(CalendarColours.stone)),
    for (final each in widget.calendar.list.writable)
      (each.path, each.title, palette.calendarTone(each.color)),
  ];

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final offered = _offered(palette);
    return PanelCard(
      label: 'New event',
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelIntro(
              'New event',
              words:
                  'A page dated ${MaterialLocalizations.of(context).formatFullDate(dayToUtc(_date))}.',
              onClose: () => Navigator.of(context).pop(),
            ),
            const SizedBox(height: Space.lg),
            SettingsField(
              controller: _title,
              label: 'Title',
              autofocus: true,
              onSubmitted: (_) => _create(),
            ),
            if (offered.length > 1) ...[
              const SizedBox(height: Space.md),
              SettingsLabel(
                'Calendar',
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: MenuButton(
                    widget.calendar.list.titleOf(_into),
                    name: 'Calendar',
                    entries: [
                      for (final (key, title, tone) in offered)
                        MenuEntry(
                          title,
                          () => _change(() => _into = key),
                          checked: key == _into,
                          icon: Icons.circle,
                          iconColor: tone.bar,
                        ),
                    ],
                  ),
                ),
              ),
            ],
            const SizedBox(height: Space.md),
            SettingsLabel(
              'Date',
              child: PickerField(
                kind: DateKind.date,
                label: 'Date',
                value: _date,
                onChanged: (day) => _change(() => _date = day),
              ),
            ),
            const SizedBox(height: Space.md),
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: SettingsLabel(
                    'Time (optional)',
                    child: PickerField(
                      kind: DateKind.time,
                      label: 'Time',
                      value: _time,
                      empty: 'All day',
                      onChanged: (time) => _change(() => _time = time),
                      onCleared: () => _change(() => _time = ''),
                    ),
                  ),
                ),
                const SizedBox(width: Space.md),
                Expanded(
                  child: SettingsLabel(
                    'Ends (optional)',
                    child: PickerField(
                      kind: DateKind.time,
                      label: 'Ends',
                      value: _endTime,
                      empty: 'No end',
                      onChanged: (time) => _change(() => _endTime = time),
                      onCleared: () => _change(() => _endTime = ''),
                    ),
                  ),
                ),
              ],
            ),
            if (_failure != null) FailureLine(_failure!),
            const SizedBox(height: Space.xl),
            PanelFooter(action: 'Make event', onAction: _create, busy: _busy),
          ],
        ),
      ),
    );
  }
}
