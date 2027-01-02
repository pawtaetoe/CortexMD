import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../state/calendar_state.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import '../layout.dart';
import 'calendar_titles.dart';

// The calendar's title, its stepper (Previous, Today, Next), the Month, Week and Agenda choice
// and the button that makes a new one, named `newLabel`; none when `onNew` is null.
class CalendarToolbar extends StatelessWidget {
  const CalendarToolbar({
    super.key,
    required this.calendar,
    required this.newLabel,
    required this.onNew,
    this.onCalendars,
  });

  final CalendarState calendar;
  final String newLabel;
  final VoidCallback? onNew;
  // Opens the list of calendars as a sheet; null where the list shows beside the grid.
  final VoidCallback? onCalendars;

  // The width the title, stepper, views and the new button fit side by side in, at the normal
  // text size.
  static const _inlineWidth = 860.0;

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
          final stacked =
              phone ||
              onCalendars != null ||
              room.maxWidth < MediaQuery.textScalerOf(context).scale(_inlineWidth);
          final title = Semantics(
            header: true,
            liveRegion: true,
            child: Text(
              _title(context),
              style: TextStyle(
                fontSize: Font.pageTitle(context),
                fontWeight: FontWeight.w600,
                letterSpacing: -0.5,
                color: palette.text,
              ),
            ),
          );
          final stepper = [
            Pressable(
              onPressed: () => calendar.step(-1),
              label: 'Previous $unit',
              padding: EdgeInsets.all(phone ? Space.md : Space.tight),
              child: Icon(AppIcons.previous, size: phone ? 22 : 18, color: palette.muted),
            ),
            LabelButton('Today', onPressed: calendar.showToday),
            Pressable(
              onPressed: () => calendar.step(1),
              label: 'Next $unit',
              padding: EdgeInsets.all(phone ? Space.md : Space.tight),
              child: Icon(AppIcons.next, size: phone ? 22 : 18, color: palette.muted),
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
            // Larger text makes the strip wider than a phone, so stacked it scrolls.
            scrolls: stacked,
            fills: phone,
          );
          final newEvent = onNew == null
              ? null
              : LabelButton(newLabel, tone: ButtonTone.primary, onPressed: onNew);
          // A phone, or a window too narrow for one row or for the list of calendars, stacks the
          // title and the new button over the stepper and the views.
          if (stacked) {
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                // Under the title where large text leaves no room beside it.
                Wrap(
                  alignment: WrapAlignment.spaceBetween,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  spacing: Space.md,
                  runSpacing: Space.sm,
                  children: [title, ?newEvent],
                ),
                const SizedBox(height: Space.sm),
                // The views drop under the stepper where they don't fit beside it.
                Wrap(
                  alignment: WrapAlignment.spaceBetween,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  runSpacing: Space.sm,
                  children: [
                    Row(mainAxisSize: MainAxisSize.min, children: stepper),
                    if (onCalendars != null) LabelButton('Calendars', onPressed: onCalendars),
                    modes,
                  ],
                ),
              ],
            );
          }
          return Row(
            children: [
              Expanded(child: title),
              ...stepper,
              const SizedBox(width: Space.md),
              modes,
              if (newEvent != null) ...[const SizedBox(width: Space.md), newEvent],
            ],
          );
        },
      ),
    );
  }
}
