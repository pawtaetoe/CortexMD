// The dialogs a palette command opens from anywhere, with the notice each says its result in.
import 'package:flutter/widgets.dart';

import '../../state/workspace.dart';
import '../calendar/new_event_dialog.dart';

// New event on today, as the Calendar's New event makes one, then says where it went.
Future<void> addEventToday(BuildContext context, Workspace workspace) =>
    addEvent(context, workspace, day: workspace.calendar.today);
