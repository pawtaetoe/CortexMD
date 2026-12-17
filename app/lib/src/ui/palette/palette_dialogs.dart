// The dialogs a palette command opens from anywhere, with the notice each says its result in.
import 'package:flutter/widgets.dart';

import '../../state/workspace.dart';
import '../calendar/new_event_dialog.dart';

// New event on today, as the Calendar's New event makes one, then says where it went.
Future<void> addEventToday(BuildContext context, Workspace workspace) async {
  final made = await showNewEvent(
    context,
    day: workspace.calendar.today,
    calendar: workspace.calendar,
    workspace: workspace,
  );
  if (made == null) return;
  final (path, title) = made;
  workspace.notices.say(
    'Made the event $title.',
    actionLabel: 'Open',
    action: () => workspace.openPage(path, title),
  );
}
