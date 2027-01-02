// The Calendar (docs/03 §4 item 9): pages with a date property shown by Month, Week or as an
// Agenda of 30 days with dated tasks. A day makes a new event page; an event drags to another
// day (or Alt+arrows from the keyboard) and shows its popover. A + on a day under the pointer, a
// double-click on it, or a click on a Week hour (which sets its time) makes one in a step.
// Arrows move the day cursor and Enter makes an event there. A cursor move redraws the two
// days it touches; the grid redraws only when the days shown or their events change
// (docs/05 §6).
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../../state/workspace.dart';
import '../layout.dart';
import '../kit/app_progress.dart';
import '../kit/buttons.dart';
import '../kit/motion.dart';
import '../kit/scroll_away_header.dart';
import '../kit/tokens.dart';
import 'calendar_body.dart';
import 'calendar_list_panel.dart';
import 'calendar_toolbar.dart';
import 'event_popover.dart';
import 'month_grid.dart';
import 'new_event_dialog.dart';

export 'event_chip.dart';

const _lineHeight = 2.0;

// A sliding line over the grid while its days are read; its room stays, so nothing moves. It
// fades in, so a quick read hardly shows it.
class _ReadingLine extends StatelessWidget {
  const _ReadingLine({required this.reading});

  final ValueListenable<bool> reading;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: _lineHeight,
    child: ValueListenableBuilder<bool>(
      valueListenable: reading,
      builder: (context, shows, _) => AnimatedSwitcher(
        duration: Motion.switchFor(context),
        child: shows
            ? const AppProgress.bar(size: _lineHeight, label: 'Reading the calendar')
            : const SizedBox.shrink(),
      ),
    ),
  );
}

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
  CalendarState get _calendar => widget.workspace.calendar;

  var _attached = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Set before the first read, which else misses the grid's first day in some locales.
    _calendar.weekStart = MaterialLocalizations.of(context).firstDayOfWeekIndex;
    if (_attached) return;
    _attached = true;
    _calendar.attach();
  }

  @override
  void dispose() {
    _calendar.detach();
    super.dispose();
  }

  Future<void> _newEvent(String day, {String? time}) =>
      addEvent(context, widget.workspace, day: day, into: widget.only, time: time);

  void _open(CalendarEvent event, BuildContext anchor) =>
      showEventPopover(anchor, widget.workspace, event);

  @override
  Widget build(BuildContext context) {
    final alone = widget.only != null;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: 'Calendar',
      child: LayoutBuilder(
        builder: (context, room) {
          final side = viewSide(context);
          final margins = EdgeInsets.fromLTRB(side, Space.xl, side, Space.lg);
          final list = CalendarListPanel.widthOf(context) + side + Space.md;
          // The list shows beside the days only while they can still be read next to it.
          final left = room.maxWidth - list - Space.xl - side;
          final beside = !alone && !isPhone(context) && left >= 7 * MonthGrid.readableDay(context);
          return Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              // Its rule runs the whole height of the sheet.
              if (beside)
                Container(
                  width: list,
                  padding: margins.copyWith(right: Space.md),
                  decoration: BoxDecoration(
                    border: Border(right: BorderSide(color: Palette.of(context).border)),
                  ),
                  child: CalendarListPanel(workspace: widget.workspace),
                ),
              // Keyed, so the days keep their place as the list comes and goes.
              Expanded(
                key: const ValueKey('days'),
                child: Padding(
                  padding: beside ? margins.copyWith(left: Space.xl) : margins,
                  child: _days(context, listBehindButton: !alone && !beside),
                ),
              ),
            ],
          );
        },
      ),
    );
  }

  Widget _days(BuildContext context, {required bool listBehindButton}) {
    final palette = Palette.of(context);
    final list = _calendar.list;
    final header = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        CalendarToolbar(
          calendar: _calendar,
          newLabel: 'New event',
          onNew: () => _newEvent(_calendar.cursor.value),
          onCalendars: listBehindButton ? () => showCalendarSheet(context, widget.workspace) : null,
        ),
        ValueListenableBuilder<String?>(
          valueListenable: _calendar.failure,
          builder: (context, failure, _) => failure == null
              ? const SizedBox(height: Space.md - _lineHeight)
              : Padding(
                  padding: const EdgeInsets.symmetric(vertical: Space.sm),
                  child: Row(
                    children: [
                      Expanded(
                        child: Semantics(
                          liveRegion: true,
                          child: Text(
                            failure,
                            style: TextStyle(fontSize: Font.ui, color: palette.error),
                          ),
                        ),
                      ),
                      // A read that failed can be tried again; a move or tick already went back.
                      if (_calendar.readFailed)
                        LabelButton('Try again', onPressed: _calendar.reload),
                    ],
                  ),
                ),
        ),
        _ReadingLine(reading: _calendar.reading),
      ],
    );
    return ScrollAwayHeader(
      header: header,
      body: CalendarBody(
        calendar: _calendar,
        events: () => list.shown(_calendar.data.value.events, only: widget.only),
        changes: list.changes,
        // A calendar shown or hidden crossfades, its events fading rather than jumping.
        revision: () => list.shownRev,
        onNewEvent: _newEvent,
        onNewEventAt: (day, time) => _newEvent(day, time: time),
        onOpen: _open,
      ),
    );
  }
}
