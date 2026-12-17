// The Calendar (docs/03 §4 item 9): pages with a date property shown by Month, Week or as an
// Agenda of 30 days with dated tasks. A day makes a new event page; an event drags to another
// day (or Alt+arrows from the keyboard) and shows its popover. Arrows move the day cursor and
// Enter makes an event there. A cursor move redraws the two days it touches; the grid redraws
// only when the days shown or their events change (docs/05 §6).
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../kit/tokens.dart';
import 'calendar_list_panel.dart';
import 'event_popover.dart';
import 'new_event_dialog.dart';

class CalendarView extends StatefulWidget {
  const CalendarView({super.key, required this.workspace, this.only});

  final Workspace workspace;
  // One calendar on its own (a calendar's path, or `CalendarList.myEvents`); null for all of
  // those not hidden.
  final String? only;

  @override
  State<CalendarView> createState() => _CalendarViewState();
}

class _CalendarViewState extends State<CalendarView> {
  final _grid = FocusNode(debugLabel: 'Calendar days');

  CalendarState get _calendar => widget.workspace.calendar;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _calendar.weekStart = MaterialLocalizations.of(context).firstDayOfWeekIndex;
  }

  @override
  void initState() {
    super.initState();
    _calendar.attach();
  }

  @override
  void dispose() {
    _calendar.detach();
    _grid.dispose();
    super.dispose();
  }

  Future<void> _newEvent(String day) async {
    final made = await showNewEvent(
      context,
      day: day,
      calendar: _calendar,
      workspace: widget.workspace,
      into: widget.only,
    );
    if (made != null && mounted) {
      final (path, title) = made;
      widget.workspace.notices.say(
        'Made the event $title.',
        actionLabel: 'Open',
        action: () => widget.workspace.openPage(path, title),
      );
    }
  }

  void _open(CalendarEvent event, BuildContext anchor) =>
      showEventPopover(anchor, widget.workspace, event);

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
    if (event.logicalKey == LogicalKeyboardKey.enter) {
      _newEvent(cursor);
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final phone = isPhone(context);
    final alone = widget.only != null;
    final list = _calendar.list;
    final body = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Toolbar(
          calendar: _calendar,
          onNewEvent: () => _newEvent(_calendar.cursor.value),
          // A phone's list of calendars is a sheet; one calendar alone has no list.
          onCalendars: phone && !alone ? () => showCalendarSheet(context, widget.workspace) : null,
        ),
        ValueListenableBuilder<String?>(
          valueListenable: _calendar.failure,
          builder: (context, failure, _) => failure == null
              ? const SizedBox(height: Space.md)
              : Padding(
                  padding: const EdgeInsets.symmetric(vertical: Space.sm),
                  child: Semantics(
                    liveRegion: true,
                    child: Text(
                      failure,
                      style: TextStyle(fontSize: Font.ui, color: palette.error),
                    ),
                  ),
                ),
        ),
        Expanded(
          child: Focus(
            focusNode: _grid,
            onKeyEvent: _key,
            child: ListenableBuilder(
              listenable: Listenable.merge([
                _calendar.mode,
                _calendar.day,
                _calendar.data,
                list.changes,
              ]),
              // Month, Week and Agenda crossfade as one view, not cell by cell; so does
              // a calendar shown or hidden, its events fading rather than jumping out.
              builder: (context, _) {
                final events = list.shown(_calendar.data.value.events, only: widget.only);
                return AnimatedSwitcher(
                  duration: Motion.switchFor(context),
                  switchInCurve: Motion.curve,
                  switchOutCurve: Motion.curve,
                  layoutBuilder: (current, previous) =>
                      Stack(fit: StackFit.expand, children: [...previous, ?current]),
                  child: KeyedSubtree(
                    key: ValueKey((_calendar.mode.value, list.shownRev)),
                    child: switch (_calendar.mode.value) {
                      CalendarMode.month => _MonthGrid(
                        calendar: _calendar,
                        events: events,
                        onNewEvent: _newEvent,
                        onOpen: _open,
                      ),
                      CalendarMode.week => _WeekColumns(
                        calendar: _calendar,
                        events: events,
                        onNewEvent: _newEvent,
                        onOpen: _open,
                      ),
                      CalendarMode.agenda => _Agenda(
                        calendar: _calendar,
                        events: events,
                        onNewEvent: _newEvent,
                        onOpen: _open,
                      ),
                    },
                  ),
                );
              },
            ),
          ),
        ),
      ],
    );
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: 'Calendar',
      child: Padding(
        padding: EdgeInsets.fromLTRB(viewSide(context), Space.xl, viewSide(context), Space.lg),
        child: phone || alone
            ? body
            : Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  CalendarListPanel(workspace: widget.workspace),
                  const SizedBox(width: Space.xl),
                  Expanded(child: body),
                ],
              ),
      ),
    );
  }
}

String _monthTitle(BuildContext context, String day) =>
    MaterialLocalizations.of(context).formatMonthYear(dayToUtc(day));

String _dayTitle(BuildContext context, String day) =>
    MaterialLocalizations.of(context).formatFullDate(dayToUtc(day));

String _weekdayShort(BuildContext context, String day) =>
    MaterialLocalizations.of(context).narrowWeekdays[weekday(day)];

class _Toolbar extends StatelessWidget {
  const _Toolbar({required this.calendar, required this.onNewEvent, this.onCalendars});

  final CalendarState calendar;
  final VoidCallback onNewEvent;
  // Opens the list of calendars as a sheet; null where the list shows beside the grid.
  final VoidCallback? onCalendars;

  // The width the title, stepper, views and New event fit side by side in.
  static const _inlineWidth = 780.0;

  String _title(BuildContext context) {
    final day = calendar.day.value;
    return switch (calendar.mode.value) {
      CalendarMode.month => _monthTitle(context, day),
      CalendarMode.week => _monthTitle(context, weekDays(day, calendar.weekStart).first),
      CalendarMode.agenda =>
        'From ${MaterialLocalizations.of(context).formatMediumDate(dayToUtc(day))}',
    };
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return LayoutBuilder(
      builder: (context, room) => ListenableBuilder(
        listenable: Listenable.merge([calendar.mode, calendar.day]),
        builder: (context, _) {
          final mode = calendar.mode.value;
          final unit = switch (mode) {
            CalendarMode.month => 'month',
            CalendarMode.week => 'week',
            CalendarMode.agenda => '30 days',
          };
          final phone = isPhone(context);
          final title = Expanded(
            child: Semantics(
              header: true,
              liveRegion: true,
              child: Text(
                _title(context),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: Font.pageTitle(context),
                  fontWeight: FontWeight.w600,
                  letterSpacing: -0.5,
                  color: palette.text,
                ),
              ),
            ),
          );
          final stepper = [
            Pressable(
              onPressed: () => calendar.step(-1),
              label: 'Previous $unit',
              padding: EdgeInsets.all(phone ? Space.md : Space.tight),
              child: Icon(Icons.chevron_left, size: phone ? 22 : 18, color: palette.muted),
            ),
            LabelButton('Today', onPressed: calendar.showToday),
            Pressable(
              onPressed: () => calendar.step(1),
              label: 'Next $unit',
              padding: EdgeInsets.all(phone ? Space.md : Space.tight),
              child: Icon(Icons.chevron_right, size: phone ? 22 : 18, color: palette.muted),
            ),
          ];
          final modes = ChoiceStrip<CalendarMode>(
            label: 'Calendar view',
            values: CalendarMode.values,
            nameOf: (mode) => switch (mode) {
              CalendarMode.month => 'Month',
              CalendarMode.week => 'Week',
              CalendarMode.agenda => 'Agenda',
            },
            chosen: mode,
            onChosen: calendar.setMode,
          );
          final newEvent = LabelButton(
            'New event',
            tone: ButtonTone.primary,
            onPressed: onNewEvent,
          );
          // A phone, or a window the list of calendars narrows, stacks the title and New event
          // over the stepper and the views.
          if (phone || room.maxWidth < _inlineWidth) {
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(children: [title, newEvent]),
                const SizedBox(height: Space.sm),
                // The views drop under the stepper where they don't fit beside it.
                Wrap(
                  alignment: WrapAlignment.spaceBetween,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  runSpacing: Space.sm,
                  children: [
                    Row(mainAxisSize: MainAxisSize.min, children: stepper),
                    if (onCalendars != null) LabelButton('Calendars', onPressed: onCalendars),
                    // Larger text makes the strip wider than a phone, so it scrolls.
                    SingleChildScrollView(scrollDirection: Axis.horizontal, child: modes),
                  ],
                ),
              ],
            );
          }
          return Row(
            children: [
              title,
              ...stepper,
              const SizedBox(width: Space.md),
              modes,
              const SizedBox(width: Space.md),
              newEvent,
            ],
          );
        },
      ),
    );
  }
}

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
  final bool showTime;
  // Fills a Week block: the time on its own line, the title wrapped below as far as fits.
  final bool fills;

  static const _lineHeight = 1.3;
  // The width of the calendar's bar down a chip's left edge.
  static const _bar = 3.0;

  void _moveBy(int days) => calendar.moveEvent(event, addDays(event.date, days));

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final allDay = event.time == null;
    final words = [if (showTime && !allDay) event.time!, event.title].join(' ');
    final style = TextStyle(fontSize: Font.small, height: _lineHeight, color: palette.text);
    Widget oneLine() => Text(words, maxLines: 1, overflow: TextOverflow.ellipsis, style: style);
    // As many lines as the block's height holds; the time alone on the first when two fit. A
    // lane too narrow for the time gives every line to the title (the tooltip has both).
    Widget wrapped() => LayoutBuilder(
      builder: (context, size) {
        final scaler = MediaQuery.textScalerOf(context);
        final line = scaler.scale(Font.small) * _lineHeight;
        final lines = ((size.maxHeight - 4) / line).floor().clamp(1, 99);
        final timed = showTime && !allDay;
        var timeFits = timed;
        if (timed) {
          final time = TextPainter(
            text: TextSpan(text: event.time, style: style),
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
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: tone.tint,
        borderRadius: BorderRadius.circular(4),
        border: lifted ? Border.all(color: palette.focus) : null,
      ),
      child: Stack(
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(
              Space.tight + _bar,
              Space.xxs,
              Space.tight,
              Space.xxs,
            ),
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
        void menu() => showMenuFrom(anchor, [
          MenuEntry('Show details', () => onOpen(event, anchor)),
          MenuEntry('Move a day earlier', () => _moveBy(-1)),
          MenuEntry('Move a day later', () => _moveBy(1)),
          MenuEntry('Move a week earlier', () => _moveBy(-7)),
          MenuEntry('Move a week later', () => _moveBy(7)),
        ]);
        return CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.arrowLeft, alt: true): () => _moveBy(-1),
            const SingleActivator(LogicalKeyboardKey.arrowRight, alt: true): () => _moveBy(1),
            const SingleActivator(LogicalKeyboardKey.arrowUp, alt: true): () => _moveBy(-7),
            const SingleActivator(LogicalKeyboardKey.arrowDown, alt: true): () => _moveBy(7),
            const SingleActivator(LogicalKeyboardKey.contextMenu): menu,
            const SingleActivator(LogicalKeyboardKey.f10, shift: true): menu,
          },
          child: Draggable<CalendarEvent>(
            data: event,
            feedback: Material(
              type: MaterialType.transparency,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 180),
                child: chip(lifted: true),
              ),
            ),
            childWhenDragging: Opacity(opacity: 0.4, child: chip()),
            child: Semantics(
              hint: 'Alt and arrows move it.',
              child: Pressable(
                onPressed: () => onOpen(event, anchor),
                // The calendar is named too, so its colour isn't the only cue.
                label:
                    '$words, ${_dayTitle(context, event.date)}'
                    '${event.calendar == null ? '' : ', ${calendar.list.titleOf(event.calendar!)}'}',
                padding: EdgeInsets.zero,
                radius: 4,
                // Chips pack tight in a day; their height is the grid's to count.
                growHit: false,
                // A block's title may be cut; hovering shows it whole.
                child: fills
                    ? Tooltip(message: words, excludeFromSemantics: true, child: chip())
                    : chip(),
              ),
            ),
          ),
        );
      },
    );
  }
}

// A day an event can be dropped on; the cursor's day is ringed, with a + for a new event.
// Pressing it (Tab to it, then Enter) puts the cursor there and hands the arrow keys back
// to the grid. `label` names the day for screen readers, keeping the chips inside it as
// nodes of their own; a cell whose child already says its day leaves it out.
class _DayCell extends StatelessWidget {
  const _DayCell({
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
    return DragTarget<CalendarEvent>(
      onWillAcceptWithDetails: (details) => details.data.date != day,
      onAcceptWithDetails: (details) => calendar.moveEvent(details.data, day),
      builder: (context, candidates, _) => ValueSelector<String, bool>(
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
                    label: 'New event on ${_dayTitle(context, day)}',
                    padding: const EdgeInsets.all(3),
                    child: Icon(Icons.add, size: 14, color: palette.muted),
                  ),
                ),
            ],
          );
          return DecoratedBox(
            position: DecorationPosition.foreground,
            decoration: BoxDecoration(
              color: candidates.isEmpty ? null : palette.accent.withAlpha(24),
              border: current || candidates.isNotEmpty
                  ? Border.all(color: palette.focus, width: 1.5)
                  : null,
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

class _DayNumber extends StatelessWidget {
  const _DayNumber({required this.day, required this.today, required this.dim});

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

class _MonthGrid extends StatelessWidget {
  const _MonthGrid({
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
                      _weekdayShort(context, day),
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
                            child: _MonthDay(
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

class _MonthDay extends StatelessWidget {
  const _MonthDay({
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
    final chip = scaler.scale(Font.small) * EventChip._lineHeight + 6;
    final more = scaler.scale(_moreSize) * 1.4 + 2;
    final room = height - _numberSize;
    var shown = count.clamp(0, _MonthGrid._shown);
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
      child: _DayCell(
        day: day,
        calendar: calendar,
        onNewEvent: onNewEvent,
        label:
            '${_dayTitle(context, day)}${today ? ', today' : ''}, '
            '${count == 0 ? 'nothing planned' : '$count ${count == 1 ? 'event' : 'events'}'}',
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
                        child: _DayNumber(day: day, today: today, dim: !inMonth),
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

class _WeekColumns extends StatelessWidget {
  const _WeekColumns({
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
    final days = weekDays(calendar.day.value, calendar.weekStart);
    final today = calendar.today;
    final words = MaterialLocalizations.of(context);
    final line = BorderSide(color: palette.border);
    // A row of seven day cells beside the hour gutter.
    Widget week(Widget Function(int at, String day) cell) => Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(width: _gutter),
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
                        _DayNumber(day: day, today: day == today, dim: false),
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
                  (at, day) => _DayCell(
                    day: day,
                    calendar: calendar,
                    onNewEvent: onNewEvent,
                    label: '${_dayTitle(context, day)}${day == today ? ', today' : ''}',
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
            child: _HourGrid(
              days: days,
              events: events,
              calendar: calendar,
              onNewEvent: onNewEvent,
              onOpen: onOpen,
            ),
          ),
        ],
      ),
    );
  }
}

// Week's hour gutter width and hour height.
const _gutter = 48.0;
const _hour = 44.0;

// The 24 hours of a week, opened at 7:00: timed events sized by their length (an hour when
// they have no end), overlapping ones side by side.
class _HourGrid extends StatefulWidget {
  const _HourGrid({
    required this.days,
    required this.events,
    required this.calendar,
    required this.onNewEvent,
    required this.onOpen,
  });

  final List<String> days;
  final List<CalendarEvent> events;
  final CalendarState calendar;
  final ValueChanged<String> onNewEvent;
  final EventTap onOpen;

  @override
  State<_HourGrid> createState() => _HourGridState();
}

class _HourGridState extends State<_HourGrid> {
  final _scroll = ScrollController(initialScrollOffset: 7 * _hour);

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
        height: 24 * _hour,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SizedBox(
              width: _gutter,
              child: ExcludeSemantics(
                child: Stack(
                  children: [
                    for (var hour = 1; hour < 24; hour++)
                      Positioned(
                        top: hour * _hour - 7,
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
                  child: DragTarget<CalendarEvent>(
                    onWillAcceptWithDetails: (details) => details.data.date != day,
                    onAcceptWithDetails: (details) => widget.calendar.moveEvent(details.data, day),
                    builder: (context, candidates, _) => LayoutBuilder(
                      builder: (context, size) => Stack(
                        children: [
                          if (candidates.isNotEmpty)
                            Positioned.fill(child: ColoredBox(color: palette.accent.withAlpha(24))),
                          for (var hour = 1; hour < 24; hour++)
                            Positioned(
                              top: hour * _hour,
                              left: 0,
                              right: 0,
                              child: Divider(height: 1, thickness: 1, color: palette.border),
                            ),
                          for (final slot in timedSlots(eventsOn(widget.events, day)))
                            Positioned(
                              top: slot.start / 60 * _hour + 1,
                              height: (slot.end - slot.start) / 60 * _hour - 2,
                              left: 2 + slot.lane * (size.maxWidth - 4) / slot.lanes,
                              width: (size.maxWidth - 4) / slot.lanes - 2,
                              child: _TimedBlock(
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

// A timed event's block: its chip, in its calendar's bar and tint, spanning its length.
class _TimedBlock extends StatelessWidget {
  const _TimedBlock({required this.event, required this.calendar, required this.onOpen});

  final CalendarEvent event;
  final CalendarState calendar;
  final EventTap onOpen;

  @override
  Widget build(BuildContext context) => SizedBox.expand(
    child: EventChip(event: event, calendar: calendar, onOpen: onOpen, fills: true),
  );
}

class _Agenda extends StatelessWidget {
  const _Agenda({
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
          _AgendaHeading('Overdue', colour: palette.error),
          for (final task in data.overdue) _TaskRow(task: task, calendar: calendar, overdue: true),
          const SizedBox(height: Space.lg),
        ],
        if (data.loaded && days.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: Space.lg),
            child: Row(
              children: [
                Flexible(child: Text('Nothing planned in these 30 days.', style: words)),
                const SizedBox(width: Space.sm),
                LabelButton('New event', onPressed: () => onNewEvent(calendar.cursor.value)),
              ],
            ),
          ),
        for (final day in days) ...[
          _DayCell(
            day: day,
            calendar: calendar,
            onNewEvent: onNewEvent,
            child: _AgendaHeading(
              '${_dayTitle(context, day)}${day == today ? ', today' : ''}',
              colour: day == today ? palette.accent : palette.text,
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
            _TaskRow(task: task, calendar: calendar, overdue: false),
          const SizedBox(height: Space.md),
        ],
      ],
    );
  }
}

class _AgendaHeading extends StatelessWidget {
  const _AgendaHeading(this.words, {required this.colour});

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

class _TaskRow extends StatelessWidget {
  const _TaskRow({required this.task, required this.calendar, required this.overdue});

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
          Checkbox(
            value: task.done,
            visualDensity: VisualDensity.compact,
            activeColor: palette.accentFill,
            semanticLabel: task.text,
            onChanged: (done) => calendar.tick(task, done ?? false),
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
                        ? '  in ${task.title}, due ${_dayTitle(context, task.date)}'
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
