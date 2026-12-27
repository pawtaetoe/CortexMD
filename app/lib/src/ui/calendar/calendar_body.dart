import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../kit/motion.dart';
import 'agenda_view.dart';
import 'event_chip.dart';
import 'month_grid.dart';
import 'week_columns.dart';

// The days of the calendar in its Month, Week or Agenda view, with the keys that move the day
// cursor (arrows) and make an event there (Enter). The views crossfade as one, not cell by
// cell; so does a change of `revision`, such as a calendar shown or hidden. `events` is read
// when the view redraws, and `changes` is what else redraws it.
class CalendarBody extends StatefulWidget {
  const CalendarBody({
    super.key,
    required this.calendar,
    required this.events,
    required this.onNewEvent,
    required this.onNewEventAt,
    required this.onOpen,
    this.changes,
    this.revision,
    this.monthScrolls = true,
  });

  final CalendarState calendar;
  final ValueGetter<List<CalendarEvent>> events;
  final ValueChanged<String> onNewEvent;
  final NewEventAt onNewEventAt;
  final EventTap onOpen;
  final Listenable? changes;
  final ValueGetter<int>? revision;
  // Off where the month is in a view that scrolls as one.
  final bool monthScrolls;

  @override
  State<CalendarBody> createState() => _CalendarBodyState();
}

class _CalendarBodyState extends State<CalendarBody> {
  final _grid = FocusNode(debugLabel: 'Calendar days');

  CalendarState get _calendar => widget.calendar;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _calendar.weekStart = MaterialLocalizations.of(context).firstDayOfWeekIndex;
  }

  @override
  void dispose() {
    _grid.dispose();
    super.dispose();
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return KeyEventResult.ignored;
    final cursor = _calendar.cursor.value;
    final step = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowLeft => -1,
      LogicalKeyboardKey.arrowRight => 1,
      LogicalKeyboardKey.arrowUp => _calendar.mode.value == CalendarMode.agenda ? -1 : -7,
      LogicalKeyboardKey.arrowDown => _calendar.mode.value == CalendarMode.agenda ? 1 : 7,
      _ => 0,
    };
    if (step != 0) {
      _calendar.moveCursor(addDays(cursor, step));
      return KeyEventResult.handled;
    }
    if (event.logicalKey == LogicalKeyboardKey.enter && _calendar.canEdit) {
      widget.onNewEvent(cursor);
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: _grid,
    onKeyEvent: _key,
    child: ListenableBuilder(
      listenable: Listenable.merge([
        _calendar.mode,
        _calendar.day,
        _calendar.data,
        ?widget.changes,
      ]),
      builder: (context, _) {
        final events = widget.events();
        return AnimatedSwitcher(
          duration: Motion.switchFor(context),
          switchInCurve: Motion.curve,
          switchOutCurve: Motion.curve,
          layoutBuilder: (current, previous) =>
              Stack(fit: StackFit.expand, children: [...previous, ?current]),
          child: KeyedSubtree(
            key: ValueKey((_calendar.mode.value, widget.revision?.call() ?? 0)),
            child: switch (_calendar.mode.value) {
              CalendarMode.month => MonthGrid(
                calendar: _calendar,
                events: events,
                onNewEvent: widget.onNewEvent,
                onOpen: widget.onOpen,
                scrolls: widget.monthScrolls,
              ),
              CalendarMode.week => WeekColumns(
                calendar: _calendar,
                events: events,
                onNewEvent: widget.onNewEvent,
                onNewEventAt: widget.onNewEventAt,
                onOpen: widget.onOpen,
              ),
              CalendarMode.agenda => AgendaView(
                calendar: _calendar,
                events: events,
                onNewEvent: widget.onNewEvent,
                onOpen: widget.onOpen,
              ),
            },
          ),
        );
      },
    ),
  );
}
