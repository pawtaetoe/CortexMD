// The Calendar (docs/03 §4 item 9): pages with a date property shown by Month, Week or as an
// Agenda of 30 days with dated tasks. A day makes a new event page; an event drags to another
// day (or Alt+arrows from the keyboard) and shows its popover. A + on a day under the pointer, a
// double-click on it, or a click on a Week hour (which sets its time) makes one in a step.
// Arrows move the day cursor and Enter makes an event there. A cursor move redraws the two
// days it touches; the grid redraws only when the days shown or their events change
// (docs/05 §6).
import 'package:flutter/material.dart';

import '../../rust/api/views.dart';
import '../../state/calendar_state.dart';
import '../../state/workspace.dart';
import '../layout.dart';
import '../kit/buttons.dart';
import '../kit/scroll_away_header.dart';
import '../kit/tokens.dart';
import 'calendar_body.dart';
import 'calendar_list_panel.dart';
import 'calendar_toolbar.dart';
import 'event_popover.dart';
import 'month_grid.dart';
import 'new_event_dialog.dart';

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
  CalendarState get _calendar => widget.workspace.calendar;

  @override
  void initState() {
    super.initState();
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
      child: Padding(
        padding: EdgeInsets.fromLTRB(viewSide(context), Space.xl, viewSide(context), Space.lg),
        child: LayoutBuilder(
          builder: (context, room) {
            // The list shows beside the days only while they can still be read next to it.
            final left = room.maxWidth - CalendarListPanel.widthOf(context) - Space.xl;
            final beside =
                !alone && !isPhone(context) && left >= 7 * MonthGrid.readableDay(context);
            return Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (beside) ...[
                  CalendarListPanel(workspace: widget.workspace),
                  const SizedBox(width: Space.xl),
                ],
                // Keyed, so the days keep their place as the list comes and goes.
                Expanded(
                  key: const ValueKey('days'),
                  child: _days(context, listBehindButton: !alone && !beside),
                ),
              ],
            );
          },
        ),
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
              ? const SizedBox(height: Space.md)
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
