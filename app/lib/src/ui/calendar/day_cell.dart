import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../kit/motion.dart';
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

// A day an event can be dropped on; the cursor's day is ringed. A + for a new event shows on
// the cursor's day (a tap on a touch screen puts it there), under the pointer, and when Tab is
// on the day; a double-click or double-tap on the day makes one too. Pressing the day (Tab to
// it, then Enter) puts the cursor there and hands the arrow keys back to the grid. `label`
// names the day for screen readers, keeping the chips inside it as nodes of their own; a cell
// whose child already says its day leaves it out.
class DayCell extends StatefulWidget {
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
  State<DayCell> createState() => _DayCellState();
}

class _DayCellState extends State<DayCell> {
  var _pointerOver = false;
  var _focusInside = false;
  // The first press of a double-click, until its window ends.
  Timer? _firstPress;
  Offset _firstAt = Offset.zero;

  String get _day => widget.day;

  @override
  void dispose() {
    _firstPress?.cancel();
    super.dispose();
  }

  // A second press close to the first, soon after, makes an event on the day. Listening on the
  // side keeps a single press as quick as ever.
  void _pressed(PointerDownEvent event) {
    if (event.buttons != kPrimaryButton || !widget.calendar.canEdit) return;
    if ((_firstPress?.isActive ?? false) &&
        (event.position - _firstAt).distance < kDoubleTapTouchSlop) {
      _firstPress!.cancel();
      widget.calendar.cursor.value = _day;
      widget.onNewEvent(_day);
      return;
    }
    _firstAt = event.position;
    _firstPress?.cancel();
    _firstPress = Timer(kDoubleTapTimeout, () {});
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final calendar = widget.calendar;
    return DayDropTarget(
      day: _day,
      calendar: calendar,
      builder: (context, hovered) => ValueSelector<String, bool>(
        listenable: calendar.cursor,
        select: (cursor) => cursor == _day,
        builder: (context, current, child) {
          final plus = calendar.canEdit && (current || _pointerOver || _focusInside);
          final cell = Stack(
            fit: StackFit.passthrough,
            children: [
              // Under the chips, so a double-click on one still opens it alone.
              Positioned.fill(
                child: Listener(behavior: HitTestBehavior.translucent, onPointerDown: _pressed),
              ),
              child!,
              Positioned(
                top: Space.xxs,
                right: Space.xxs,
                // Fades in and out; gone, it is out of reach of Tab and screen readers too.
                child: AnimatedSwitcher(
                  duration: Motion.colourFor(context),
                  switchInCurve: Motion.curve,
                  switchOutCurve: Motion.curve,
                  child: plus
                      ? Pressable(
                          key: const ValueKey('plus'),
                          onPressed: () => widget.onNewEvent(_day),
                          label: 'New ${calendar.noun} on ${dayTitle(context, _day)}',
                          padding: const EdgeInsets.all(3),
                          child: Icon(Icons.add, size: 14, color: palette.muted),
                        )
                      : const SizedBox.shrink(key: ValueKey('none')),
                ),
              ),
            ],
          );
          return MouseRegion(
            onEnter: (_) => setState(() => _pointerOver = true),
            onExit: (_) => setState(() => _pointerOver = false),
            child: Focus(
              canRequestFocus: false,
              skipTraversal: true,
              // Only the keyboard's focus counts; a click leaves none to keep the + shown.
              onFocusChange: (focused) => setState(
                () => _focusInside =
                    focused &&
                    FocusManager.instance.highlightMode == FocusHighlightMode.traditional,
              ),
              child: DecoratedBox(
                position: DecorationPosition.foreground,
                decoration: BoxDecoration(
                  color: hovered ? palette.accent.withAlpha(24) : null,
                  border: current || hovered ? Border.all(color: palette.focus, width: 1.5) : null,
                  borderRadius: BorderRadius.circular(Space.radiusSm),
                ),
                child: Pressable(
                  onPressed: () {
                    calendar.cursor.value = _day;
                    Focus.maybeOf(context)?.requestFocus();
                  },
                  label: widget.label,
                  padding: EdgeInsets.zero,
                  hoverFill: Palette.clear,
                  growHit: false,
                  child: widget.label == null
                      ? cell
                      : Semantics(explicitChildNodes: true, child: cell),
                ),
              ),
            ),
          );
        },
        child: widget.child,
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
