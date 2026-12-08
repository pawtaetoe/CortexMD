// New event (docs/03 §4 item 9): a page on the chosen day, with a time and end time when
// given. It goes where New page would put it. The dialog stays, saying why, if it fails.
import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../core/backend.dart';
import '../../state/calendar_state.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../popup.dart';
import '../settings/settings_parts.dart';
import '../tokens.dart';

// The new event's path and title, or null when cancelled.
Future<(String, String)?> showNewEvent(
  BuildContext context, {
  required String day,
  required CalendarState calendar,
  required Workspace workspace,
}) => showPanel<(String, String)>(
  context,
  (context) => _NewEvent(day: day, calendar: calendar, side: workspace.defaultSide),
);

class _NewEvent extends StatefulWidget {
  const _NewEvent({required this.day, required this.calendar, required this.side});

  final String day;
  final CalendarState calendar;
  final String side;

  @override
  State<_NewEvent> createState() => _NewEventState();
}

class _NewEventState extends State<_NewEvent> {
  final _title = TextEditingController();
  late final _date = TextEditingController(text: widget.day);
  final _time = TextEditingController();
  final _endTime = TextEditingController();
  var _busy = false;
  String? _failure;

  @override
  void dispose() {
    for (final field in [_title, _date, _time, _endTime]) {
      field.dispose();
    }
    super.dispose();
  }

  // Why the fields can't make an event, or null when they can.
  String? _invalid() {
    final (date, time, end) = (_date.text.trim(), _time.text.trim(), _endTime.text.trim());
    if (_title.text.trim().isEmpty) return 'Give the event a title.';
    if (!isDay(date)) return 'Write the date as YYYY-MM-DD, like ${widget.day}.';
    if (time.isNotEmpty && !isTime(time)) return 'Write the time as HH:MM, like 09:30.';
    if (end.isNotEmpty && time.isEmpty) return 'Add a start time before an end time.';
    if (end.isNotEmpty && (!isTime(end) || end.compareTo(time) <= 0)) {
      return 'The end time must be an HH:MM after the start.';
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
    try {
      final path = await widget.calendar.createEvent(
        title: title,
        date: _date.text.trim(),
        time: _time.text.trim().isEmpty ? null : _time.text.trim(),
        endTime: _endTime.text.trim().isEmpty ? null : _endTime.text.trim(),
        side: widget.side,
      );
      if (mounted) Navigator.of(context).pop((path, title));
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _busy = false;
          _failure = 'Couldn’t make the event. ${failureWords(error)}';
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return PanelCard(
      label: 'New event',
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('New event', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.xs),
            Text(
              'A page dated ${MaterialLocalizations.of(context).formatFullDate(dayToUtc(widget.day))}.',
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
            const SizedBox(height: Space.lg),
            SettingsField(
              controller: _title,
              label: 'Title',
              autofocus: true,
              onSubmitted: (_) => _create(),
            ),
            const SizedBox(height: Space.md),
            SettingsField(controller: _date, label: 'Date', hint: 'YYYY-MM-DD'),
            const SizedBox(height: Space.md),
            Row(
              children: [
                Expanded(
                  child: SettingsField(controller: _time, label: 'Time (optional)', hint: 'HH:MM'),
                ),
                const SizedBox(width: Space.md),
                Expanded(
                  child: SettingsField(
                    controller: _endTime,
                    label: 'Ends (optional)',
                    hint: 'HH:MM',
                  ),
                ),
              ],
            ),
            if (_failure != null) FailureLine(_failure!),
            const SizedBox(height: Space.xl),
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                LabelButton('Cancel', onPressed: () => Navigator.of(context).pop()),
                const SizedBox(width: Space.sm),
                LabelButton(
                  'Make event',
                  tone: ButtonTone.primary,
                  busy: _busy,
                  onPressed: _create,
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
