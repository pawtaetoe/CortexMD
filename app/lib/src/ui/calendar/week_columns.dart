import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../kit/scroll_away_header.dart';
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

  // The all-day row's most height at the normal text size; it scrolls past it.
  static const _allDayMost = 96.0;
  static const _letterLine = 1.25;

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: _week);

  Widget _week(BuildContext context, BoxConstraints room) {
    final palette = Palette.of(context);
    final days = weekDays(calendar.day.value, calendar.weekStart);
    final today = calendar.today;
    final words = MaterialLocalizations.of(context);
    final scaler = MediaQuery.textScalerOf(context);
    final line = BorderSide(color: palette.border);
    final gutter = _gutterOf(scaler);
    // A day's letter goes over its number where they don't fit side by side.
    final number = DayNumber.sizeOf(scaler);
    final letter = scaler.scale(Font.small) * _letterLine;
    final inline = (room.maxWidth - gutter) / 7 >= letter + Space.xs + number + 2 * Space.sm;
    final heading = (inline ? number : letter + number) + 2 * Space.tight;
    final allDay = math.max(
      EventChip.heightOf(scaler) + Space.xs,
      math.min(scaler.scale(_allDayMost), (room.maxHeight - heading) / 2),
    );
    // A row of seven day cells beside the hour gutter.
    Widget week(Widget Function(int at, String day) cell) => Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SizedBox(width: gutter),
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
              height: heading,
              child: week(
                (at, day) => Padding(
                  padding: EdgeInsets.symmetric(horizontal: inline ? Space.sm : 0),
                  // The narrowest screens shrink them to fit.
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    alignment: inline ? Alignment.centerLeft : Alignment.center,
                    child: Flex(
                      direction: inline ? Axis.horizontal : Axis.vertical,
                      spacing: inline ? Space.xs : 0,
                      children: [
                        Text(
                          words.narrowWeekdays[weekday(day)],
                          style: TextStyle(
                            fontSize: Font.small,
                            height: _letterLine,
                            color: palette.faint,
                          ),
                        ),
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
              constraints: BoxConstraints(maxHeight: allDay),
              child: SingleChildScrollView(
                primary: false,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(minHeight: 28),
                  child: IntrinsicHeight(child: week((at, day) => _allDayCell(context, day))),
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

  Widget _allDayCell(BuildContext context, String day) {
    final shown = [
      for (final event in eventsOn(events, day))
        if (event.time == null || isMultiDay(event)) event,
    ];
    return DayCell(
      day: day,
      calendar: calendar,
      onNewEvent: onNewEvent,
      // It would cover the first event; a press on an hour still makes one.
      adds: shown.isEmpty,
      label: '${dayTitle(context, day)}${day == calendar.today ? ', today' : ''}',
      child: Padding(
        padding: const EdgeInsets.all(Space.xs),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            for (final event in shown)
              Padding(
                padding: const EdgeInsets.only(bottom: Space.xxs),
                child: EventChip(event: event, calendar: calendar, onOpen: onOpen),
              ),
          ],
        ),
      ),
    );
  }
}

// Week's hour gutter width and hour height at the normal text size; both grow with it.
const hourGutter = 48.0;
const hourHeight = 44.0;

double _gutterOf(TextScaler scaler) => scaler.scale(hourGutter - Space.sm) + Space.sm;
double _hourHeightOf(TextScaler scaler) => scaler.scale(hourHeight);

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
  late final _scroll = ScrollAwayHeader.listController(
    context,
    start: 7 * _hourHeightOf(MediaQuery.textScalerOf(context)),
  );

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final line = BorderSide(color: palette.border);
    final scaler = MediaQuery.textScalerOf(context);
    final hourHeight = _hourHeightOf(scaler);
    return SingleChildScrollView(
      controller: _scroll,
      child: SizedBox(
        height: 24 * hourHeight,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SizedBox(
              width: _gutterOf(scaler),
              child: ExcludeSemantics(
                child: Stack(
                  children: [
                    for (var hour = 1; hour < 24; hour++)
                      Positioned(
                        // Level with its hour's line.
                        top: hour * hourHeight - scaler.scale(7),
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
  double get _slotHeight => _hourHeightOf(MediaQuery.textScalerOf(context)) / 2;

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
