import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../kit/motion.dart';
import '../kit/tokens.dart';
import 'calendar_titles.dart';
import 'day_cell.dart';
import 'event_chip.dart';

// Six weeks sharing the height there is. A week never gets less than its number, an event and
// "+N more" at the reader's text size: where six of those don't fit, they scroll under the
// weekdays' names, the cursor's week kept in view.
class MonthGrid extends StatefulWidget {
  const MonthGrid({
    super.key,
    required this.calendar,
    required this.events,
    required this.onNewEvent,
    required this.onOpen,
    this.scrolls = true,
  });

  final CalendarState calendar;
  // The events of the calendars shown.
  final List<CalendarEvent> events;
  final ValueChanged<String> onNewEvent;
  final EventTap onOpen;
  // Off where the month is in a view that scrolls as one.
  final bool scrolls;

  // Chips a day shows before "+N more".
  static const _shown = 3;

  // The least width of a day that shows an event's time beside a few letters of its title.
  static double readableDay(BuildContext context) =>
      MediaQuery.textScalerOf(context).scale(Font.small) * 7;

  // The least height of the weeks: in each a day with one event and "+N more".
  static double leastHeight(BuildContext context) {
    final scaler = MediaQuery.textScalerOf(context);
    return _weekCount *
        (DayNumber.sizeOf(scaler) +
            MonthDay.chipRoom(scaler) +
            MonthDay.moreRoom(scaler) +
            MonthDay.around);
  }

  static const _weekCount = 6;

  @override
  State<MonthGrid> createState() => _MonthGridState();
}

class _MonthGridState extends State<MonthGrid> {
  final _weeks = [for (var week = 0; week < MonthGrid._weekCount; week++) GlobalKey()];

  CalendarState get _calendar => widget.calendar;

  @override
  void initState() {
    super.initState();
    _calendar.cursor.addListener(_cursorMoved);
    _reveal(animate: false);
  }

  @override
  void didUpdateWidget(MonthGrid old) {
    super.didUpdateWidget(old);
    if (old.calendar == _calendar) return;
    old.calendar.cursor.removeListener(_cursorMoved);
    _calendar.cursor.addListener(_cursorMoved);
  }

  @override
  void dispose() {
    _calendar.cursor.removeListener(_cursorMoved);
    super.dispose();
  }

  void _cursorMoved() => _reveal(animate: true);

  // Scrolls just far enough to show the cursor's week whole, once the month is laid out.
  void _reveal({required bool animate}) {
    if (!widget.scrolls) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final days = monthDays(_calendar.day.value, _calendar.weekStart);
      final at = days.indexOf(_calendar.cursor.value);
      final week = at < 0 ? null : _weeks[at ~/ 7].currentContext;
      if (week == null) return;
      final position = Scrollable.of(week).position;
      for (final edge in const [
        ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
        ScrollPositionAlignmentPolicy.keepVisibleAtStart,
      ]) {
        position.ensureVisible(
          week.findRenderObject()!,
          duration: animate ? Motion.colourFor(context) : Duration.zero,
          curve: Motion.curve,
          alignmentPolicy: edge,
        );
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final anchor = _calendar.day.value;
    final days = monthDays(anchor, _calendar.weekStart);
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
                      maxLines: 1,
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
            clipBehavior: Clip.antiAlias,
            child: LayoutBuilder(
              builder: (context, room) {
                final weeks = _weekRows(context, days, anchor, room.maxWidth / 7);
                if (!widget.scrolls) return weeks;
                return SingleChildScrollView(
                  child: SizedBox(
                    height: math.max(room.maxHeight, MonthGrid.leastHeight(context)),
                    child: weeks,
                  ),
                );
              },
            ),
          ),
        ),
      ],
    );
  }

  Widget _weekRows(BuildContext context, List<String> days, String anchor, double width) {
    final today = _calendar.today;
    final showTimes = width >= MonthGrid.readableDay(context);
    final adds = width >= MonthDay.around + 2 * DayNumber.sizeOf(MediaQuery.textScalerOf(context));
    return Column(
      children: [
        for (var week = 0; week < MonthGrid._weekCount; week++)
          Expanded(
            key: _weeks[week],
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final day in days.skip(week * 7).take(7))
                  Expanded(
                    child: MonthDay(
                      day: day,
                      events: eventsOn(widget.events, day),
                      today: day == today,
                      inMonth: sameMonth(day, anchor),
                      calendar: _calendar,
                      onNewEvent: widget.onNewEvent,
                      onOpen: widget.onOpen,
                      lastColumn: weekday(day) == (_calendar.weekStart + 6) % 7,
                      lastRow: week == MonthGrid._weekCount - 1,
                      showTimes: showTimes,
                      adds: adds,
                    ),
                  ),
              ],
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
    required this.showTimes,
    required this.adds,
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
  // Whether the day is wide enough for its events' times, and for the + beside its number.
  final bool showTimes;
  final bool adds;

  // How many chips fit in `height` under the day's number, leaving room for "+N more" when
  // some are left out; at most three.
  static int fitting(int count, double height, TextScaler scaler) {
    final room = height - DayNumber.sizeOf(scaler);
    var shown = count.clamp(0, MonthGrid._shown);
    while (shown > 0 && shown * chipRoom(scaler) + (count > shown ? moreRoom(scaler) : 0) > room) {
      shown--;
    }
    return shown;
  }

  // The heights of a chip and of "+N more", each with the gap over it.
  static double chipRoom(TextScaler scaler) => EventChip.heightOf(scaler) + Space.xxs;
  static double moreRoom(TextScaler scaler) => scaler.scale(_moreSize) * _moreLine + Space.xxs;

  // The day's padding at both sides, with its hairline.
  static const around = 2 * Space.xs + 1;

  static const _moreSize = Font.small;
  static const _moreLine = 1.4;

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
        adds: adds,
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
              // The narrowest days have room for how many more alone.
              final narrow = size.maxWidth < MediaQuery.textScalerOf(context).scale(_moreSize) * 5;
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
                          child: EventChip(
                            event: event,
                            calendar: calendar,
                            onOpen: onOpen,
                            showTime: showTimes,
                          ),
                        ),
                      if (more > 0)
                        Padding(
                          padding: EdgeInsets.only(top: Space.xxs, left: narrow ? 0 : Space.tight),
                          child: Text(
                            narrow ? '+$more' : '+$more more',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: _moreSize,
                              height: _moreLine,
                              color: palette.muted,
                            ),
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
