import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../kit/tokens.dart';
import 'calendar_titles.dart';
import 'day_cell.dart';
import 'event_chip.dart';

class MonthGrid extends StatelessWidget {
  const MonthGrid({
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

  // Chips a day shows before "+N more".
  static const _shown = 3;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final anchor = calendar.day.value;
    final days = monthDays(anchor, calendar.weekStart);
    final today = calendar.today;
    return Column(
      children: [
        Row(
          children: [
            for (final day in days.take(7))
              Expanded(
                child: Padding(
                  padding: const EdgeInsets.only(bottom: Space.xs, left: Space.xs),
                  child: ExcludeSemantics(
                    child: Text(
                      weekdayShort(context, day),
                      style: TextStyle(fontSize: Font.small, color: palette.faint),
                    ),
                  ),
                ),
              ),
          ],
        ),
        Expanded(
          child: Container(
            decoration: BoxDecoration(
              border: Border.all(color: palette.border),
              borderRadius: BorderRadius.circular(Space.radius),
            ),
            child: Column(
              children: [
                for (var week = 0; week < 6; week++)
                  Expanded(
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        for (final day in days.skip(week * 7).take(7))
                          Expanded(
                            child: MonthDay(
                              day: day,
                              events: eventsOn(events, day),
                              today: day == today,
                              inMonth: sameMonth(day, anchor),
                              calendar: calendar,
                              onNewEvent: onNewEvent,
                              onOpen: onOpen,
                              lastColumn: weekday(day) == (calendar.weekStart + 6) % 7,
                              lastRow: week == 5,
                            ),
                          ),
                      ],
                    ),
                  ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class MonthDay extends StatelessWidget {
  const MonthDay({
    super.key,
    required this.day,
    required this.events,
    required this.today,
    required this.inMonth,
    required this.calendar,
    required this.onNewEvent,
    required this.onOpen,
    required this.lastColumn,
    required this.lastRow,
  });

  final String day;
  final List<CalendarEvent> events;
  final bool today;
  final bool inMonth;
  final CalendarState calendar;
  final ValueChanged<String> onNewEvent;
  final EventTap onOpen;
  final bool lastColumn;
  final bool lastRow;

  // How many chips fit in `height` under the day's number, leaving room for "+N more" when
  // some are left out; at most three.
  static int fitting(int count, double height, TextScaler scaler) {
    final chip = scaler.scale(Font.small) * EventChip.lineHeight + 6;
    final more = scaler.scale(_moreSize) * 1.4 + 2;
    final room = height - _numberSize;
    var shown = count.clamp(0, MonthGrid._shown);
    while (shown > 0 && shown * chip + (count > shown ? more : 0) > room) {
      shown--;
    }
    return shown;
  }

  static const _numberSize = 24.0;
  static const _moreSize = Font.small;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final count = events.length;
    return Container(
      decoration: BoxDecoration(
        color: inMonth ? null : palette.sidebar,
        border: Border(
          right: lastColumn ? BorderSide.none : BorderSide(color: palette.border),
          bottom: lastRow ? BorderSide.none : BorderSide(color: palette.border),
        ),
      ),
      child: DayCell(
        day: day,
        calendar: calendar,
        onNewEvent: onNewEvent,
        label:
            '${dayTitle(context, day)}${today ? ', today' : ''}, '
            '${count == 0 ? 'nothing planned' : '$count ${calendar.noun}${count == 1 ? '' : 's'}'}',
        child: Padding(
          padding: const EdgeInsets.all(Space.xs),
          // A short window shows fewer chips, so nothing overflows the cell.
          child: LayoutBuilder(
            builder: (context, size) {
              final shown = fitting(count, size.maxHeight, MediaQuery.textScalerOf(context));
              final more = count - shown;
              return ClipRect(
                child: OverflowBox(
                  alignment: Alignment.topCenter,
                  minHeight: 0,
                  maxHeight: double.infinity,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Align(
                        alignment: Alignment.topLeft,
                        child: DayNumber(day: day, today: today, dim: !inMonth),
                      ),
                      for (final event in events.take(shown))
                        Padding(
                          padding: const EdgeInsets.only(top: Space.xxs),
                          child: EventChip(event: event, calendar: calendar, onOpen: onOpen),
                        ),
                      if (more > 0)
                        Padding(
                          padding: const EdgeInsets.only(top: Space.xxs, left: Space.tight),
                          child: Text(
                            '+$more more',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(fontSize: _moreSize, color: palette.muted),
                          ),
                        ),
                    ],
                  ),
                ),
              );
            },
          ),
        ),
      ),
    );
  }
}
