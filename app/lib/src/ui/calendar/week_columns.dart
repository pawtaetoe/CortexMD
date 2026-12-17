import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../kit/tokens.dart';
import 'calendar_titles.dart';
import 'day_cell.dart';
import 'event_chip.dart';

// Makes an event on `day` starting at `time` (`HH:MM`).
typedef NewEventAt = void Function(String day, String time);

class WeekColumns extends StatelessWidget {
  const WeekColumns({
    super.key,
    required this.calendar,
    required this.events,
    required this.onNewEvent,
    required this.onNewEventAt,
    required this.onOpen,
  });

  final CalendarState calendar;
  // The events of the calendars shown.
  final List<CalendarEvent> events;
  final ValueChanged<String> onNewEvent;
  // An event on a day at a time, from a click on an hour.
  final NewEventAt onNewEventAt;
  final EventTap onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final days = weekDays(calendar.day.value, calendar.weekStart);
    final today = calendar.today;
    final words = MaterialLocalizations.of(context);
    final line = BorderSide(color: palette.border);
    // A row of seven day cells beside the hour gutter.
    Widget week(Widget Function(int at, String day) cell) => Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(width: hourGutter),
        for (final (at, day) in days.indexed)
          Expanded(
            child: DecoratedBox(
              decoration: BoxDecoration(border: Border(left: line)),
              child: cell(at, day),
            ),
          ),
      ],
    );
    return Container(
      decoration: BoxDecoration(
        border: Border.all(color: palette.border),
        borderRadius: BorderRadius.circular(Space.radius),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ExcludeSemantics(
            child: SizedBox(
              height: 36,
              child: week(
                (at, day) => Padding(
                  padding: const EdgeInsets.symmetric(horizontal: Space.sm),
                  // A day on a narrow screen shrinks its letter and number to fit.
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    alignment: Alignment.centerLeft,
                    child: Row(
                      children: [
                        Text(
                          words.narrowWeekdays[weekday(day)],
                          style: TextStyle(fontSize: Font.small, color: palette.faint),
                        ),
                        const SizedBox(width: Space.xs),
                        DayNumber(day: day, today: day == today, dim: false),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
          // All-day and multi-day events, over the hours.
          DecoratedBox(
            decoration: BoxDecoration(
              border: Border(top: line, bottom: line),
            ),
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 28, maxHeight: 96),
              child: IntrinsicHeight(
                child: week(
                  (at, day) => DayCell(
                    day: day,
                    calendar: calendar,
                    onNewEvent: onNewEvent,
                    label: '${dayTitle(context, day)}${day == today ? ', today' : ''}',
                    child: Padding(
                      padding: const EdgeInsets.all(Space.xs),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          for (final event in eventsOn(events, day))
                            if (event.time == null || isMultiDay(event))
                              Padding(
                                padding: const EdgeInsets.only(bottom: Space.xxs),
                                child: EventChip(event: event, calendar: calendar, onOpen: onOpen),
                              ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
          Expanded(
            child: HourGrid(
              days: days,
              events: events,
              calendar: calendar,
              onNewEventAt: onNewEventAt,
              onOpen: onOpen,
            ),
          ),
        ],
      ),
    );
  }
}

// Week's hour gutter width and hour height.
const hourGutter = 48.0;
const hourHeight = 44.0;

// The 24 hours of a week, opened at 7:00: timed events sized by their length (an hour when
// they have no end), overlapping ones side by side.
class HourGrid extends StatefulWidget {
  const HourGrid({
    super.key,
    required this.days,
    required this.events,
    required this.calendar,
    required this.onNewEventAt,
    required this.onOpen,
  });

  final List<String> days;
  final List<CalendarEvent> events;
  final CalendarState calendar;
  final NewEventAt onNewEventAt;
  final EventTap onOpen;

  @override
  State<HourGrid> createState() => HourGridState();
}

class HourGridState extends State<HourGrid> {
  final _scroll = ScrollController(initialScrollOffset: 7 * hourHeight);

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final line = BorderSide(color: palette.border);
    return SingleChildScrollView(
      controller: _scroll,
      child: SizedBox(
        height: 24 * hourHeight,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SizedBox(
              width: hourGutter,
              child: ExcludeSemantics(
                child: Stack(
                  children: [
                    for (var hour = 1; hour < 24; hour++)
                      Positioned(
                        top: hour * hourHeight - 7,
                        right: Space.sm,
                        child: Text(
                          // As the event chips write times.
                          '${hour.toString().padLeft(2, '0')}:00',
                          style: TextStyle(fontSize: Font.small, color: palette.faint),
                        ),
                      ),
                  ],
                ),
              ),
            ),
            for (final day in widget.days)
              Expanded(
                child: DecoratedBox(
                  decoration: BoxDecoration(border: Border(left: line)),
                  // The day's cell with its ring and + sits in the all-day row.
                  child: DayDropTarget(
                    day: day,
                    calendar: widget.calendar,
                    builder: (context, hovered) => LayoutBuilder(
                      builder: (context, size) => Stack(
                        children: [
                          if (hovered)
                            Positioned.fill(child: ColoredBox(color: palette.accent.withAlpha(24))),
                          // Under the lines and blocks: a click on an hour makes an event there.
                          Positioned.fill(
                            child: _Slots(
                              day: day,
                              calendar: widget.calendar,
                              onNewEventAt: widget.onNewEventAt,
                            ),
                          ),
                          for (var hour = 1; hour < 24; hour++)
                            Positioned(
                              top: hour * hourHeight,
                              left: 0,
                              right: 0,
                              child: IgnorePointer(
                                child: Divider(height: 1, thickness: 1, color: palette.border),
                              ),
                            ),
                          for (final slot in timedSlots(eventsOn(widget.events, day)))
                            Positioned(
                              top: slot.start / 60 * hourHeight + 1,
                              height: (slot.end - slot.start) / 60 * hourHeight - 2,
                              left: 2 + slot.lane * (size.maxWidth - 4) / slot.lanes,
                              width: (size.maxWidth - 4) / slot.lanes - 2,
                              child: TimedBlock(
                                event: slot.event,
                                calendar: widget.calendar,
                                onOpen: widget.onOpen,
                              ),
                            ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

// A day's column of half-hour slots: the one under the pointer is tinted, and a click on it
// puts the cursor on the day and makes an event at that time.
class _Slots extends StatefulWidget {
  const _Slots({required this.day, required this.calendar, required this.onNewEventAt});

  final String day;
  final CalendarState calendar;
  final NewEventAt onNewEventAt;

  @override
  State<_Slots> createState() => _SlotsState();
}

class _SlotsState extends State<_Slots> {
  static const _slotHeight = hourHeight / 2;

  int? _over;

  int _at(double y) => (y ~/ _slotHeight).clamp(0, 47);

  void _hover(int? slot) {
    if (slot != _over) setState(() => _over = slot);
  }

  @override
  Widget build(BuildContext context) {
    final over = _over;
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onHover: (event) => _hover(_at(event.localPosition.dy)),
      onExit: (_) => _hover(null),
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTapUp: (tap) {
          widget.calendar.cursor.value = widget.day;
          if (widget.calendar.canEdit) {
            widget.onNewEventAt(widget.day, slotTime(_at(tap.localPosition.dy)));
          }
        },
        child: Stack(
          children: [
            if (over != null)
              Positioned(
                top: over * _slotHeight,
                left: 0,
                right: 0,
                height: _slotHeight,
                child: ColoredBox(color: Palette.of(context).hover),
              ),
          ],
        ),
      ),
    );
  }
}

// The start of the `slot`th half hour of a day, as `HH:MM`.
String slotTime(int slot) =>
    '${(slot ~/ 2).toString().padLeft(2, '0')}:${slot.isEven ? '00' : '30'}';

// A timed event's block: its chip, in its calendar's bar and tint, spanning its length.
class TimedBlock extends StatelessWidget {
  const TimedBlock({super.key, required this.event, required this.calendar, required this.onOpen});

  final CalendarEvent event;
  final CalendarState calendar;
  final EventTap onOpen;

  @override
  Widget build(BuildContext context) => SizedBox.expand(
    child: EventChip(event: event, calendar: calendar, onOpen: onOpen, fills: true),
  );
}
