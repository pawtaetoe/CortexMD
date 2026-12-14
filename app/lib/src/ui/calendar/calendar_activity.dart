// A calendar's activity (Phase E3 fills this in): who changed what in it lately.
import 'package:flutter/widgets.dart';

import '../../rust/api/views.dart';
import '../../state/workspace.dart';

// Opens `calendar`'s activity; the list's ⋯ menu calls it.
Future<void> showCalendarActivity(
  BuildContext context,
  Workspace workspace,
  CalendarInfo calendar,
) async => workspace.notices.say('Activity for ${calendar.title} is coming soon.');
