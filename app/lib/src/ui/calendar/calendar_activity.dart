// A calendar's Activity (shared calendars, default 7): the server's newest changes to its
// page and the events below it, 50 at a time, in the rows of a space's Recent changes. A
// Local calendar has no server history, so it says when activity shows instead.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../rust/api/views.dart';
import '../../state/workspace.dart';
import '../kit/popup.dart';
import '../spaces/changes_view.dart';
import '../kit/tokens.dart';
import '../views/simple_views.dart';

Future<void> showCalendarActivity(
  BuildContext context,
  Workspace workspace,
  CalendarInfo calendar,
) => showPanel<void>(
  context,
  (context) => CalendarActivity(workspace: workspace, calendar: calendar),
);

class CalendarActivity extends StatelessWidget {
  const CalendarActivity({super.key, required this.workspace, required this.calendar});

  final Workspace workspace;
  final CalendarInfo calendar;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final side = calendar.side;
    void close() => Navigator.of(context).pop();
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.escape): close},
      child: PanelCard(
        label: 'Activity in ${calendar.title}',
        width: 560,
        child: FocusScope(
          autofocus: true,
          child: Padding(
            padding: const EdgeInsets.all(Space.xl),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                PanelHeading('Activity in ${calendar.title}', onClose: close),
                const SizedBox(height: Space.md),
                if (side == 'local')
                  Text('Activity shows once the calendar is on Server.', style: viewWords(palette))
                else
                  ChangeList(
                    workspace: workspace,
                    read: (before) =>
                        workspace.backend.calendarChanges(calendar.path, before: before),
                    empty: 'No changes yet. New and changed events show here.',
                    // Only a space's pages have their versions on the server.
                    diffs: side.startsWith('space:'),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
