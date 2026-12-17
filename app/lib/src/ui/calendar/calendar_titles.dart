import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';

// The calendar views write days and months the same way.
String monthTitle(BuildContext context, String day) =>
    MaterialLocalizations.of(context).formatMonthYear(dayToUtc(day));

String dayTitle(BuildContext context, String day) =>
    MaterialLocalizations.of(context).formatFullDate(dayToUtc(day));

String weekdayShort(BuildContext context, String day) =>
    MaterialLocalizations.of(context).narrowWeekdays[weekday(day)];
