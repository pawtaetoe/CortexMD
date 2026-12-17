// The Calendar (docs/03 §4 item 9): pages with a date property shown by Month, Week or as an
// Agenda of 30 days with dated tasks. A day makes a new event page; an event drags to another
// day (or Alt+arrows from the keyboard) and shows its popover. A + on a day under the pointer, a
// double-click on it, or a click on a Week hour (which sets its time) makes one in a step.
// Arrows move the day cursor and Enter makes an event there. A cursor move redraws the two days it touches; the grid redraws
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
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'agenda_view.dart';
import 'calendar_list_panel.dart';
import 'calendar_titles.dart';
import 'event_popover.dart';
import 'month_grid.dart';
import 'new_event_dialog.dart';
import 'week_columns.dart';

export 'event_chip.dart';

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

  Future<void> _newEvent(String day, {String? time}) async {
    final made = await showNewEvent(
      context,
      day: day,
      calendar: _calendar,
      workspace: widget.workspace,
      into: widget.only,
      time: time,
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
                      CalendarMode.month => MonthGrid(
                        calendar: _calendar,
                        events: events,
                        onNewEvent: _newEvent,
                        onOpen: _open,
                      ),
                      CalendarMode.week => WeekColumns(
                        calendar: _calendar,
                        events: events,
                        onNewEvent: _newEvent,
                        onNewEventAt: (day, time) => _newEvent(day, time: time),
                        onOpen: _open,
                      ),
                      CalendarMode.agenda => AgendaView(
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
      CalendarMode.month => monthTitle(context, day),
      CalendarMode.week => monthTitle(context, weekDays(day, calendar.weekStart).first),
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
