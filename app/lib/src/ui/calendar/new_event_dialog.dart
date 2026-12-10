// New event (docs/03 §4 item 9): a page on the chosen day, with a time and end time when
// given. It goes where New page would put it. The dialog stays, saying why, if it fails.
import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../core/backend.dart';
import '../../state/calendar_state.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../page/property_fields.dart';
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

// A field under its label, as SettingsField sets its own.
class _Labelled extends StatelessWidget {
  const _Labelled(this.label, this.field);

  final String label;
  final Widget field;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        label,
        style: TextStyle(fontSize: Font.small, color: Palette.of(context).muted),
      ),
      const SizedBox(height: Space.xs),
      field,
    ],
  );
}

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
  // Picked, so always a real `YYYY-MM-DD`; the times `HH:MM`, or '' for none.
  late var _date = widget.day;
  var _time = '';
  var _endTime = '';
  var _busy = false;
  String? _failure;

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  // Why the fields can't make an event, or null when they can.
  String? _invalid() {
    if (_title.text.trim().isEmpty) return 'Give the event a title.';
    if (_endTime.isNotEmpty && _time.isEmpty) return 'Add a start time before an end time.';
    if (_endTime.isNotEmpty && _endTime.compareTo(_time) <= 0) {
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
    try {
      final path = await widget.calendar.createEvent(
        title: title,
        date: _date,
        time: _time.isEmpty ? null : _time,
        endTime: _endTime.isEmpty ? null : _endTime,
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
            _Labelled(
              'Date',
              PickerField(
                kind: DateKind.date,
                label: 'Date',
                value: _date,
                onChanged: (day) => setState(() => _date = day),
              ),
            ),
            const SizedBox(height: Space.md),
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: _Labelled(
                    'Time (optional)',
                    PickerField(
                      kind: DateKind.time,
                      label: 'Time',
                      value: _time,
                      empty: 'All day',
                      onChanged: (time) => setState(() => _time = time),
                      onCleared: () => setState(() => _time = ''),
                    ),
                  ),
                ),
                const SizedBox(width: Space.md),
                Expanded(
                  child: _Labelled(
                    'Ends (optional)',
                    PickerField(
                      kind: DateKind.time,
                      label: 'Ends',
                      value: _endTime,
                      onChanged: (time) => setState(() => _endTime = time),
                      onCleared: () => setState(() => _endTime = ''),
                    ),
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
