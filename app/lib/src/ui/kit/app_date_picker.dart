// A date picker in the calendar's look: a month of days under its title, today ringed, the
// chosen day filled. A tap on a day picks it and closes, with no OK. The arrow keys move by a
// day or a week, Page Up and Down by a month, Enter and Space pick, Escape closes. It opens as
// a popover under the field, or a sheet on a phone; days are a finger's height on a touch screen.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../calendar/calendar_dates.dart';
import '../layout.dart';
import 'app_icons.dart';
import 'buttons.dart';
import 'motion.dart';
import 'popup.dart';
import 'pressable.dart';
import 'tokens.dart';

// The first and last day a `YYYY-MM-DD` holds.
const _firstDay = '0001-01-01';
const _lastDay = '9999-12-31';

// The popover's width: seven days of at least 40 px, and the popover's padding.
const _pickerWidth = 320.0;

// Opens the date picker under the widget at `context`; the day picked as `YYYY-MM-DD`, or
// null when it is closed without one. It starts on `value`, else `start`, else today.
// `onCleared` adds a Clear button, which closes it and runs `onCleared`.
Future<String?> showAppDatePicker(
  BuildContext context, {
  required String label,
  String? value,
  String? start,
  VoidCallback? onCleared,
}) => showPopoverFrom<String>(
  context,
  label: label,
  width: _pickerWidth,
  builder: (context) => AppDatePicker(
    selected: value,
    start: start,
    onPicked: (day) => Navigator.of(context).pop(day),
    onCleared: onCleared == null
        ? null
        : () {
            Navigator.of(context).pop();
            onCleared();
          },
  ),
);

class AppDatePicker extends StatefulWidget {
  const AppDatePicker({
    super.key,
    this.selected,
    this.start,
    required this.onPicked,
    this.onCleared,
  });

  // The chosen day, filled; none when it is not a real `YYYY-MM-DD`.
  final String? selected;
  // The day the keyboard starts on and the month shown, when none is chosen; today by default.
  final String? start;
  final ValueChanged<String> onPicked;
  // Shows a Clear button that runs it; the caller closes the picker.
  final VoidCallback? onCleared;

  @override
  State<AppDatePicker> createState() => _AppDatePickerState();
}

class _StepIntent extends Intent {
  const _StepIntent({this.days = 0, this.months = 0});

  final int days;
  final int months;
}

class _AppDatePickerState extends State<AppDatePicker> with SingleTickerProviderStateMixin {
  // Read each time, so a picker left open past midnight moves Today on.
  String get _today => todayDay();
  late final String? _selected = _real(widget.selected);
  late String _cursor = _selected ?? _real(widget.start) ?? _today;
  // A month's days slide in from the side it was reached from, on a spring.
  late final _enter = AnimationController(vsync: this, value: 1);
  var _from = 1;
  // Whether the keyboard has the grid, so its ring shows.
  var _ringed = false;

  static String? _real(String? day) => day != null && isDay(day) ? day : null;

  @override
  void dispose() {
    _enter.dispose();
    super.dispose();
  }

  void _go(String day) {
    // Compared as dates: a year of five digits sorts before 9999 as text.
    final date = dayToUtc(day);
    final next = date.isBefore(dayToUtc(_firstDay))
        ? _firstDay
        : date.isAfter(dayToUtc(_lastDay))
        ? _lastDay
        : day;
    if (next == _cursor) return;
    final changed = !sameMonth(next, _cursor);
    _from = next.compareTo(_cursor) > 0 ? 1 : -1;
    setState(() => _cursor = next);
    if (!changed || Motion.reduced(context)) return;
    _enter
      ..value = 0
      ..animateWith(Motion.pop(0, 1, 0));
  }

  void _step(_StepIntent intent) {
    var next = _cursor;
    if (intent.months != 0) next = shiftMonths(next, intent.months);
    if (intent.days != 0) next = addDays(next, intent.days);
    _go(next);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final words = MaterialLocalizations.of(context);
    final phone = isPhone(context);
    final weekStart = words.firstDayOfWeekIndex;
    final days = monthDays(_cursor, weekStart);
    final height = isTouch(context) ? touchTarget : 36.0;
    final nudge = phone ? Space.md : Space.tight;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Semantics(
                header: true,
                liveRegion: true,
                child: Text(
                  words.formatMonthYear(dayToUtc(_cursor)),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: Font.body,
                    fontWeight: FontWeight.w600,
                    color: palette.text,
                  ),
                ),
              ),
            ),
            Pressable(
              onPressed: () => _step(const _StepIntent(months: -1)),
              label: 'Previous month',
              padding: EdgeInsets.all(nudge),
              child: Icon(AppIcons.previous, size: phone ? 22 : 18, color: palette.muted),
            ),
            Pressable(
              onPressed: () => _step(const _StepIntent(months: 1)),
              label: 'Next month',
              padding: EdgeInsets.all(nudge),
              child: Icon(AppIcons.next, size: phone ? 22 : 18, color: palette.muted),
            ),
          ],
        ),
        const SizedBox(height: Space.xs),
        Row(
          children: [
            for (final day in days.take(7))
              Expanded(
                child: ExcludeSemantics(
                  child: Center(
                    child: Text(
                      words.narrowWeekdays[weekday(day)],
                      style: TextStyle(fontSize: Font.small, color: palette.faint),
                    ),
                  ),
                ),
              ),
          ],
        ),
        const SizedBox(height: Space.xs),
        FocusableActionDetector(
          autofocus: true,
          onShowFocusHighlight: (ringed) => setState(() => _ringed = ringed),
          shortcuts: const {
            SingleActivator(LogicalKeyboardKey.arrowLeft): _StepIntent(days: -1),
            SingleActivator(LogicalKeyboardKey.arrowRight): _StepIntent(days: 1),
            SingleActivator(LogicalKeyboardKey.arrowUp): _StepIntent(days: -7),
            SingleActivator(LogicalKeyboardKey.arrowDown): _StepIntent(days: 7),
            SingleActivator(LogicalKeyboardKey.pageUp): _StepIntent(months: -1),
            SingleActivator(LogicalKeyboardKey.pageDown): _StepIntent(months: 1),
            SingleActivator(LogicalKeyboardKey.enter): ActivateIntent(),
            SingleActivator(LogicalKeyboardKey.space): ActivateIntent(),
          },
          actions: {
            _StepIntent: CallbackAction<_StepIntent>(onInvoke: _step),
            ActivateIntent: CallbackAction<ActivateIntent>(
              onInvoke: (_) => widget.onPicked(_cursor),
            ),
          },
          child: AnimatedBuilder(
            animation: _enter,
            builder: (context, grid) {
              final t = _enter.value;
              if (t == 1) return grid!;
              return Opacity(
                opacity: Motion.popOpacity(t),
                child: Transform.translate(
                  offset: Offset(_from * Motion.popShift * 2 * (1 - t), 0),
                  child: grid,
                ),
              );
            },
            child: Column(
              children: [
                for (var week = 0; week < monthGridDays ~/ 7; week++)
                  Row(
                    children: [
                      for (final day in days.skip(week * 7).take(7))
                        Expanded(
                          child: _DayCell(
                            day: day,
                            height: height,
                            inMonth: sameMonth(day, _cursor),
                            today: day == _today,
                            selected: day == _selected,
                            ringed: _ringed && day == _cursor,
                            onPicked: () => widget.onPicked(day),
                          ),
                        ),
                    ],
                  ),
              ],
            ),
          ),
        ),
        const SizedBox(height: Space.sm),
        Row(
          children: [
            LabelButton('Today', onPressed: () => widget.onPicked(_today)),
            const Spacer(),
            if (widget.onCleared != null) LabelButton('Clear', onPressed: widget.onCleared),
          ],
        ),
      ],
    );
  }
}

class _DayCell extends StatefulWidget {
  const _DayCell({
    required this.day,
    required this.height,
    required this.inMonth,
    required this.today,
    required this.selected,
    required this.ringed,
    required this.onPicked,
  });

  final String day;
  final double height;
  final bool inMonth;
  final bool today;
  final bool selected;
  // The keyboard is on it.
  final bool ringed;
  final VoidCallback onPicked;

  @override
  State<_DayCell> createState() => _DayCellState();
}

class _DayCellState extends State<_DayCell> {
  var _hovered = false;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final date = dayToUtc(widget.day);
    final disc = widget.height - 4;
    final Color ink = widget.selected
        ? palette.onAccent
        : widget.inMonth
        ? palette.text
        : palette.faint;
    return Semantics(
      button: true,
      selected: widget.selected,
      label:
          '${MaterialLocalizations.of(context).formatFullDate(date)}'
          '${widget.today ? ', today' : ''}',
      onTap: widget.onPicked,
      excludeSemantics: true,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: widget.onPicked,
          child: SizedBox(
            height: widget.height,
            child: Center(
              child: AnimatedContainer(
                duration: Motion.colourFor(context),
                curve: Motion.curve,
                width: disc,
                height: disc,
                alignment: Alignment.center,
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  color: widget.selected
                      ? palette.accentFill
                      : _hovered
                      ? palette.hover
                      : palette.hover.withAlpha(0),
                  border: Border.all(
                    color: widget.ringed
                        ? palette.focus
                        : widget.today && !widget.selected
                        ? palette.accentText
                        : palette.focus.withAlpha(0),
                    width: widget.ringed ? 2 : 1,
                  ),
                ),
                child: Text(
                  '${date.day}',
                  style: TextStyle(
                    fontSize: Font.uiFor(context),
                    fontWeight: widget.today || widget.selected ? FontWeight.w600 : FontWeight.w400,
                    color: ink,
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
