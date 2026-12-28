import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../kit/app_checkbox.dart';
import '../kit/buttons.dart';
import '../kit/tokens.dart';
import 'calendar_titles.dart';
import 'day_cell.dart';
import 'event_chip.dart';

class AgendaView extends StatelessWidget {
  const AgendaView({
    super.key,
    required this.calendar,
    required this.events,
    required this.onNewEvent,
    required this.onOpen,
  });

  final CalendarState calendar;
  // The events of the calendars shown.
  final List<CalendarEvent> events;
  final ValueChanged<String> onNewEvent;
  final EventTap onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final data = calendar.data.value;
    final today = calendar.today;
    final days = [
      for (final day in daysFrom(calendar.day.value, agendaDays))
        if (eventsOn(events, day).isNotEmpty || tasksOn(data.tasks, day).isNotEmpty) day,
    ];
    final words = TextStyle(fontSize: Font.ui, color: palette.muted);
    return ListView(
      children: [
        if (data.overdue.isNotEmpty) ...[
          AgendaHeading('Overdue', colour: palette.error),
          for (final task in data.overdue)
            AgendaTaskRow(task: task, calendar: calendar, overdue: true),
          const SizedBox(height: Space.lg),
        ],
        if (data.loaded && days.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: Space.lg),
            child: Row(
              children: [
                Flexible(child: Text('Nothing planned in these 30 days.', style: words)),
                const SizedBox(width: Space.sm),
                if (calendar.canEdit)
                  LabelButton(
                    'New ${calendar.noun}',
                    onPressed: () => onNewEvent(calendar.cursor.value),
                  ),
              ],
            ),
          ),
        for (final day in days) ...[
          DayCell(
            day: day,
            calendar: calendar,
            onNewEvent: onNewEvent,
            // Clear of the +.
            child: Padding(
              padding: EdgeInsets.only(right: DayNumber.sizeOf(MediaQuery.textScalerOf(context))),
              child: AgendaHeading(
                '${dayTitle(context, day)}${day == today ? ', today' : ''}',
                colour: day == today ? palette.accentText : palette.text,
              ),
            ),
          ),
          for (final event in eventsOn(events, day))
            Padding(
              padding: const EdgeInsets.only(left: Space.lg, bottom: Space.xs),
              child: Align(
                alignment: Alignment.centerLeft,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 420),
                  child: EventChip(event: event, calendar: calendar, onOpen: onOpen),
                ),
              ),
            ),
          for (final task in tasksOn(data.tasks, day))
            AgendaTaskRow(task: task, calendar: calendar, overdue: false),
          const SizedBox(height: Space.md),
        ],
      ],
    );
  }
}

class AgendaHeading extends StatelessWidget {
  const AgendaHeading(this.words, {super.key, required this.colour});

  final String words;
  final Color colour;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: Space.xs, horizontal: Space.xs),
    child: Semantics(
      header: true,
      child: Text(
        words,
        style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: colour),
      ),
    ),
  );
}

class AgendaTaskRow extends StatelessWidget {
  const AgendaTaskRow({
    super.key,
    required this.task,
    required this.calendar,
    required this.overdue,
  });

  final CalendarTask task;
  final CalendarState calendar;
  final bool overdue;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(left: Space.md),
      child: Row(
        children: [
          AppCheckbox(
            value: task.done,
            label: task.text,
            onChanged: (done) => calendar.tick(task, done),
          ),
          Expanded(
            child: Text.rich(
              TextSpan(
                children: [
                  TextSpan(
                    text: task.text,
                    style: TextStyle(
                      color: task.done ? palette.faint : palette.text,
                      decoration: task.done ? TextDecoration.lineThrough : null,
                    ),
                  ),
                  TextSpan(
                    text: overdue
                        ? '  in ${task.title}, due ${dayTitle(context, task.date)}'
                        : '  in ${task.title}',
                    style: TextStyle(color: palette.faint, fontSize: Font.small),
                  ),
                ],
              ),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(fontSize: Font.ui),
            ),
          ),
        ],
      ),
    );
  }
}
