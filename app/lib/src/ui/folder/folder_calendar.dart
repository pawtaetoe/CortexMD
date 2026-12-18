// A page's sub-pages on a calendar, in the Calendar's own Month, Week and Agenda views: a page
// sits on the day of the view's date property and spans days to its End date. Dragging a page
// to another day (or Alt and the arrows) changes the date; a + on a day, a double-click on it
// or a click on a Week hour adds a sub-page starting on that day. Pages with no day wait in a
// "No date" row above the days, to drag onto one (after a long press on touch). Nothing moves or
// is added where the page is read-only.
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../folder/folder_rows.dart';
import '../../rust/api/views.dart';
import '../../state/folder_calendar.dart';
import '../../state/folder_state.dart';
import '../../state/workspace.dart';
import '../calendar/calendar_body.dart';
import '../calendar/calendar_titles.dart';
import '../calendar/calendar_toolbar.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import '../layout.dart';
import 'relation_picker.dart';

class FolderCalendarView extends StatefulWidget {
  const FolderCalendarView({
    super.key,
    required this.workspace,
    required this.folder,
    required this.links,
  });

  final Workspace workspace;
  final FolderState folder;
  final FolderLinks links;

  @override
  State<FolderCalendarView> createState() => _FolderCalendarViewState();
}

// The height the calendar, its toolbar and the tray need to show a month's chips; the folder
// view gives it at least this, scrolling as one where the window is shorter.
const calendarLeastHeight = 600.0;

// A tray chip's height at the normal text size.
const _trayChipHeight = 28.0;

class _FolderCalendarViewState extends State<FolderCalendarView> {
  late final FolderCalendar _calendar;

  @override
  void initState() {
    super.initState();
    _calendar = FolderCalendar(
      widget.workspace.backend,
      widget.folder,
      editable: widget.links.editable,
    );
  }

  @override
  void dispose() {
    _calendar.dispose();
    super.dispose();
  }

  void _add(String day, {String? time}) {
    final add = widget.links.addPage;
    if (add == null || !_calendar.canEdit) return;
    _calendar.cursor.value = day;
    add(_calendar.startingOn(day, time: time));
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      CalendarToolbar(
        calendar: _calendar,
        newLabel: 'New page',
        onNew: _calendar.canEdit && widget.links.addPage != null
            ? () => _add(_calendar.cursor.value)
            : null,
      ),
      const SizedBox(height: Space.md),
      _NoDate(calendar: _calendar, links: widget.links),
      Expanded(
        child: CalendarBody(
          calendar: _calendar,
          events: () => _calendar.data.value.events,
          onNewEvent: _add,
          onNewEventAt: (day, time) => _add(day, time: time),
          onOpen: (event, _) => widget.links.openPage(event.path, event.title),
        ),
      ),
    ],
  );
}

// The pages with no day, in a row above the calendar: a drag onto a day gives them it.
class _NoDate extends StatelessWidget {
  const _NoDate({required this.calendar, required this.links});

  final FolderCalendar calendar;
  final FolderLinks links;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<List<FolderRow>>(
      valueListenable: calendar.noDate,
      builder: (context, rows, _) {
        if (rows.isEmpty) return const SizedBox.shrink();
        final name = calendar.property == dateKey
            ? 'No date'
            : 'No ${columnLabel(calendar.property).toLowerCase()}';
        return Padding(
          padding: const EdgeInsets.only(bottom: Space.md),
          child: Semantics(
            container: true,
            explicitChildNodes: true,
            label: '$name, ${rows.length}',
            child: Row(
              children: [
                ExcludeSemantics(
                  child: Text(
                    '$name · ${rows.length}',
                    style: TextStyle(
                      fontSize: Font.small,
                      fontWeight: FontWeight.w600,
                      color: palette.muted,
                    ),
                  ),
                ),
                const SizedBox(width: Space.md),
                // A row of its own height, grown with the text size, that scrolls sideways
                // when the pages are many.
                Expanded(
                  child: SizedBox(
                    height:
                        math.max(
                          minHit(context),
                          MediaQuery.textScalerOf(context).scale(_trayChipHeight),
                        ) +
                        Space.xs,
                    child: ListView.separated(
                      scrollDirection: Axis.horizontal,
                      itemCount: rows.length,
                      separatorBuilder: (_, _) => const SizedBox(width: Space.sm),
                      itemBuilder: (context, at) => Center(
                        child: _TrayChip(
                          key: ValueKey(rows[at].path),
                          row: rows[at],
                          calendar: calendar,
                          links: links,
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}

// A page without a day: opens on a press, drags onto a day, and the Menu key or Shift+F10
// offers the same from the keyboard.
class _TrayChip extends StatelessWidget {
  const _TrayChip({super.key, required this.row, required this.calendar, required this.links});

  final FolderRow row;
  final FolderCalendar calendar;
  final FolderLinks links;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final title = row.title.isEmpty ? 'Untitled' : row.title;
    final moves = calendar.canEdit;
    Widget chip({bool lifted = false}) => Container(
      constraints: const BoxConstraints(maxWidth: 220),
      padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.xs),
      decoration: BoxDecoration(
        color: palette.raised,
        borderRadius: BorderRadius.circular(Space.radiusSm),
        border: Border.all(color: lifted ? palette.focus : palette.border),
      ),
      child: Text(
        '${row.icon == null ? '' : '${row.icon} '}$title',
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(fontSize: Font.ui, color: palette.text),
      ),
    );
    return Builder(
      builder: (anchor) {
        void menu() => showMenuFrom(anchor, [
          MenuEntry('Open', () => links.openRow(row)),
          if (moves)
            MenuEntry(
              'Put on ${dayTitle(context, calendar.cursor.value)}',
              () => calendar.moveEvent(calendar.undated(row), calendar.cursor.value),
            ),
        ]);
        final button = Semantics(
          hint: moves ? 'Drag it onto a day to give it a date.' : null,
          child: Pressable(
            onPressed: () => links.openRow(row),
            label: 'Open $title',
            padding: EdgeInsets.zero,
            child: chip(),
          ),
        );
        final feedback = Material(type: MaterialType.transparency, child: chip(lifted: true));
        final dragged = Opacity(opacity: 0.4, child: chip());
        return CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.contextMenu): menu,
            const SingleActivator(LogicalKeyboardKey.f10, shift: true): menu,
          },
          // On touch a swipe scrolls the tray, so a chip lifts on a long press.
          child: !moves
              ? button
              : isTouch(context)
              ? LongPressDraggable<CalendarEvent>(
                  data: calendar.undated(row),
                  feedback: feedback,
                  childWhenDragging: dragged,
                  child: button,
                )
              : Draggable<CalendarEvent>(
                  data: calendar.undated(row),
                  feedback: feedback,
                  childWhenDragging: dragged,
                  child: button,
                ),
        );
      },
    );
  }
}
