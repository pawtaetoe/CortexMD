import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../kit/tokens.dart';
import 'calendar_titles.dart';

// Moves an event dropped on it to `day`; `builder` is told whether one is over it.
class DayDropTarget extends StatelessWidget {
  const DayDropTarget({
    super.key,
    required this.day,
    required this.calendar,
    required this.builder,
  });

  final String day;
  final CalendarState calendar;
  final Widget Function(BuildContext context, bool hovered) builder;

  @override
  Widget build(BuildContext context) => DragTarget<CalendarEvent>(
    onWillAcceptWithDetails: (details) => details.data.date != day,
    onAcceptWithDetails: (details) => calendar.moveEvent(details.data, day),
    builder: (context, candidates, _) => builder(context, candidates.isNotEmpty),
  );
}

// A day an event can be dropped on; the cursor's day is ringed, with a + for a new event.
// Pressing it (Tab to it, then Enter) puts the cursor there and hands the arrow keys back
// to the grid. `label` names the day for screen readers, keeping the chips inside it as
// nodes of their own; a cell whose child already says its day leaves it out.
class DayCell extends StatelessWidget {
  const DayCell({
    super.key,
    required this.day,
    required this.calendar,
    required this.onNewEvent,
    required this.child,
    this.label,
  });

  final String day;
  final CalendarState calendar;
  final ValueChanged<String> onNewEvent;
  final Widget child;
  final String? label;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return DayDropTarget(
      day: day,
      calendar: calendar,
      builder: (context, hovered) => ValueSelector<String, bool>(
        listenable: calendar.cursor,
        select: (cursor) => cursor == day,
        builder: (context, current, child) {
          final cell = Stack(
            fit: StackFit.passthrough,
            children: [
              child!,
              if (current)
                Positioned(
                  top: Space.xxs,
                  right: Space.xxs,
                  child: Pressable(
                    onPressed: () => onNewEvent(day),
                    label: 'New event on ${dayTitle(context, day)}',
                    padding: const EdgeInsets.all(3),
                    child: Icon(Icons.add, size: 14, color: palette.muted),
                  ),
                ),
            ],
          );
          return DecoratedBox(
            position: DecorationPosition.foreground,
            decoration: BoxDecoration(
              color: hovered ? palette.accent.withAlpha(24) : null,
              border: current || hovered ? Border.all(color: palette.focus, width: 1.5) : null,
              borderRadius: BorderRadius.circular(Space.radiusSm),
            ),
            child: Pressable(
              onPressed: () {
                calendar.cursor.value = day;
                Focus.maybeOf(context)?.requestFocus();
              },
              label: label,
              padding: EdgeInsets.zero,
              hoverFill: Palette.clear,
              growHit: false,
              child: label == null ? cell : Semantics(explicitChildNodes: true, child: cell),
            ),
          );
        },
        child: child,
      ),
    );
  }
}

class DayNumber extends StatelessWidget {
  const DayNumber({super.key, required this.day, required this.today, required this.dim});

  final String day;
  final bool today;
  final bool dim;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      width: 24,
      height: 24,
      alignment: Alignment.center,
      decoration: today ? BoxDecoration(color: palette.accentFill, shape: BoxShape.circle) : null,
      child: Text(
        '${dayToUtc(day).day}',
        style: TextStyle(
          fontSize: Font.small,
          fontWeight: today ? FontWeight.w600 : FontWeight.w400,
          color: today
              ? palette.onAccent
              : dim
              ? palette.faint
              : palette.text,
        ),
      ),
    );
  }
}
