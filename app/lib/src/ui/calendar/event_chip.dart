import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../kit/held_draggable.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import '../layout.dart';
import 'calendar_titles.dart';

// Shows an event's popover beside `anchor`, the chip pressed.
typedef EventTap = void Function(CalendarEvent event, BuildContext anchor);

// An event as a chip: shows its popover, drags to another day, Alt+arrows move it, and the
// Menu key or Shift+F10 opens a menu of those.
class EventChip extends StatelessWidget {
  const EventChip({
    super.key,
    required this.event,
    required this.calendar,
    required this.onOpen,
    this.showTime = true,
    this.fills = false,
  });

  final CalendarEvent event;
  final CalendarState calendar;
  final EventTap onOpen;
  // Off where a day is too narrow for a time and a title; screen readers hear it all the same.
  final bool showTime;
  // Fills a Week block: the time on its own line, the title wrapped below as far as fits.
  final bool fills;

  static const lineHeight = 1.3;
  // The width of the calendar's bar down a chip's left edge.
  static const _bar = 3.0;

  // The height of a chip of one line at the text size `scaler` gives.
  static double heightOf(TextScaler scaler) =>
      math.max(minHitDesktop, scaler.scale(Font.small) * lineHeight + 2 * Space.xxs);

  void _moveBy(int days) => calendar.moveEvent(event, addDays(event.date, days));

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final allDay = event.time == null;
    final words = [if (!allDay) event.time!, event.title].join(' ');
    final style = TextStyle(fontSize: Font.small, height: lineHeight, color: palette.text);
    Widget oneLine() => Text(
      showTime ? words : event.title,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: style,
    );
    // As many lines as the block's height holds; the time alone on the first when two fit. A
    // lane too narrow for the time gives every line to the title (the tooltip has both).
    Widget wrapped() => LayoutBuilder(
      builder: (context, size) {
        final scaler = MediaQuery.textScalerOf(context);
        final line = scaler.scale(Font.small) * lineHeight;
        final lines = ((size.maxHeight - 4) / line).floor().clamp(1, 99);
        final timed = showTime && !allDay;
        var timeFits = timed;
        if (timed) {
          final time = TextPainter(
            // In the font it is drawn in.
            text: TextSpan(
              text: event.time,
              style: DefaultTextStyle.of(context).style.merge(style),
            ),
            textDirection: TextDirection.ltr,
            textScaler: scaler,
          )..layout();
          timeFits = time.width <= size.maxWidth;
          time.dispose();
        }
        if (timed && !timeFits) {
          return Text(
            event.title,
            maxLines: lines,
            overflow: TextOverflow.ellipsis,
            style: style.copyWith(fontWeight: FontWeight.w500),
          );
        }
        if (lines < 2 || !timed) {
          return Text(words, maxLines: lines, overflow: TextOverflow.ellipsis, style: style);
        }
        return Text.rich(
          TextSpan(
            children: [
              TextSpan(
                text: '${event.time!}\n',
                style: TextStyle(color: palette.muted),
              ),
              TextSpan(
                text: event.title,
                style: const TextStyle(fontWeight: FontWeight.w500),
              ),
            ],
          ),
          maxLines: lines,
          overflow: TextOverflow.ellipsis,
          style: style,
        );
      },
    );
    // Its calendar's bar and tint; a bar can't take the rounded border, so it is laid over.
    final tone = palette.calendarTone(calendar.list.colourOf(event.calendar));
    Widget chip({bool lifted = false}) => Container(
      constraints: BoxConstraints(minHeight: heightOf(MediaQuery.textScalerOf(context))),
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: tone.tint,
        borderRadius: BorderRadius.circular(Space.radiusMark),
        border: lifted ? Border.all(color: palette.focus) : null,
      ),
      child: Stack(
        alignment: fills && !lifted
            ? AlignmentDirectional.topStart
            : AlignmentDirectional.centerStart,
        children: [
          Padding(
            // A narrow day's chip gives its room to letters.
            padding: showTime
                ? const EdgeInsets.fromLTRB(Space.tight + _bar, Space.xxs, Space.tight, Space.xxs)
                : const EdgeInsets.fromLTRB(Space.xs + _bar, Space.xxs, Space.xxs, Space.xxs),
            child: fills && !lifted ? wrapped() : oneLine(),
          ),
          Positioned(
            left: 0,
            top: 0,
            bottom: 0,
            width: _bar,
            child: ColoredBox(color: tone.bar),
          ),
        ],
      ),
    );
    return Builder(
      builder: (anchor) {
        // A page that can't be changed only opens.
        final moves = calendar.canEdit;
        void menu() => showMenuFrom(anchor, [
          MenuEntry('Show details', () => onOpen(event, anchor)),
          if (moves) ...[
            MenuEntry('Move a day earlier', () => _moveBy(-1)),
            MenuEntry('Move a day later', () => _moveBy(1)),
            MenuEntry('Move a week earlier', () => _moveBy(-7)),
            MenuEntry('Move a week later', () => _moveBy(7)),
          ],
        ]);
        final button = Semantics(
          hint: moves ? 'Alt and arrows move it.' : null,
          child: Pressable(
            onPressed: () => onOpen(event, anchor),
            // The calendar is named too, so its colour isn't the only cue.
            label:
                '$words, ${dayTitle(context, event.date)}'
                '${event.calendar == null ? '' : ', ${calendar.list.titleOf(event.calendar!)}'}',
            padding: EdgeInsets.zero,
            radius: 4,
            // Chips pack tight in a day; their height is the grid's to count.
            growHit: false,
            // A narrow chip or a block may leave out words; hovering shows them all.
            child: fills || !showTime
                ? Tooltip(
                    message: words,
                    excludeFromSemantics: true,
                    // On touch a long press lifts the chip.
                    triggerMode: isTouch(context) ? TooltipTriggerMode.manual : null,
                    child: chip(),
                  )
                : chip(),
          ),
        );
        return CallbackShortcuts(
          bindings: {
            if (moves) ...{
              const SingleActivator(LogicalKeyboardKey.arrowLeft, alt: true): () => _moveBy(-1),
              const SingleActivator(LogicalKeyboardKey.arrowRight, alt: true): () => _moveBy(1),
              const SingleActivator(LogicalKeyboardKey.arrowUp, alt: true): () => _moveBy(-7),
              const SingleActivator(LogicalKeyboardKey.arrowDown, alt: true): () => _moveBy(7),
            },
            const SingleActivator(LogicalKeyboardKey.contextMenu): menu,
            const SingleActivator(LogicalKeyboardKey.f10, shift: true): menu,
          },
          child: moves
              ? HeldDraggable<CalendarEvent>(
                  data: event,
                  feedback: Material(
                    type: MaterialType.transparency,
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 180),
                      child: chip(lifted: true),
                    ),
                  ),
                  childWhenDragging: Opacity(opacity: 0.4, child: chip()),
                  child: button,
                )
              : button,
        );
      },
    );
  }
}
