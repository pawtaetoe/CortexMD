// A time picker made to be fast: a field to type the time in ("9:30", "930", "2:30 pm", "14"),
// over a list of times every half hour. A tap on a time picks it and closes, with no OK; Up and
// Down move through the list, Enter picks, Escape closes. It opens as a popover under the field,
// or a sheet on a phone, where the field waits for a tap so the keyboard doesn't cover the list.
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../calendar/calendar_dates.dart';
import '../layout.dart';
import 'app_icons.dart';
import 'buttons.dart';
import 'motion.dart';
import 'popup.dart';
import 'tokens.dart';

const _pickerWidth = 248.0;
// The list's rows at once on a computer, the last one cut off so it shows it scrolls.
const _shownRows = 6.5;
// Minutes between the list's times.
const _stepMinutes = 30;
// Where the cursor starts when no time is chosen.
const _defaultTime = '09:00';

// The time `text` says, as `HH:MM`, or null when it says none. Reads "9", "9:30", "930", "0930",
// "14:05", "9.30", "9am", "9:30 pm" and "12 a".
String? parseTypedTime(String text) {
  final match = RegExp(r'^(\d{1,2})(?:[:.h]?(\d{2}))?(am|pm|a|p)?$')
      .firstMatch(text.toLowerCase().replaceAll(RegExp(r'\s+'), ''));
  if (match == null) return null;
  var hour = int.parse(match[1]!);
  final minute = int.tryParse(match[2] ?? '0')!;
  if (minute > 59) return null;
  if (match[3] case final period?) {
    if (hour < 1 || hour > 12) return null;
    hour = hour % 12 + (period.startsWith('p') ? 12 : 0);
  } else if (hour > 23) {
    return null;
  }
  return '${hour.toString().padLeft(2, '0')}:${minute.toString().padLeft(2, '0')}';
}

// Opens the time picker under the widget at `context`; the time picked as `HH:MM`, or null
// when it is closed without one. It starts on `value`, else 9:00. `onCleared` adds a Clear
// button, which closes it and runs `onCleared`.
Future<String?> showAppTimePicker(
  BuildContext context, {
  required String label,
  String? value,
  VoidCallback? onCleared,
}) => showPopoverFrom<String>(
  context,
  label: label,
  width: _pickerWidth,
  builder: (context) => AppTimePicker(
    selected: value,
    onPicked: (time) => Navigator.of(context).pop(time),
    onCleared: onCleared == null
        ? null
        : () {
            Navigator.of(context).pop();
            onCleared();
          },
  ),
);

class AppTimePicker extends StatefulWidget {
  const AppTimePicker({super.key, this.selected, required this.onPicked, this.onCleared});

  // The chosen time, ticked; none when it is not a real `HH:MM`.
  final String? selected;
  final ValueChanged<String> onPicked;
  // Shows a Clear button that runs it; the caller closes the picker.
  final VoidCallback? onCleared;

  @override
  State<AppTimePicker> createState() => _AppTimePickerState();
}

class _AppTimePickerState extends State<AppTimePicker> {
  static final _steps = [
    for (var minutes = 0; minutes < 24 * 60; minutes += _stepMinutes)
      '${(minutes ~/ 60).toString().padLeft(2, '0')}:${(minutes % 60).toString().padLeft(2, '0')}',
  ];

  late final String? _selected = switch (widget.selected) {
    final time? when isTime(time) => paddedTime(time),
    _ => null,
  };
  late String _cursor = _selected ?? _defaultTime;
  final _field = TextEditingController();
  final _scroll = ScrollController();
  var _unreadable = false;
  // Set once a time is picked, so a second Enter does nothing.
  var _done = false;

  // The half hours, with the chosen and the typed time among them where they fall between.
  List<String> get _rows => {..._steps, ?_selected, ?parseTypedTime(_field.text)}.toList()..sort();

  double _rowHeight(BuildContext context) => isTouch(context) ? touchTarget : 34;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _reveal(jump: true));
  }

  @override
  void dispose() {
    _field.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _pick(String time) {
    if (_done) return;
    _done = true;
    widget.onPicked(time);
  }

  // Scrolls the list just far enough to show the cursor's row; at once for the first view.
  void _reveal({bool jump = false}) {
    if (!mounted || !_scroll.hasClients) return;
    final position = _scroll.position;
    final height = _rowHeight(context);
    final top = _rows.indexOf(_cursor) * height;
    final double target;
    if (jump) {
      target = top - (position.viewportDimension - height) / 2;
    } else if (top < position.pixels) {
      target = top;
    } else if (top + height > position.pixels + position.viewportDimension) {
      target = top + height - position.viewportDimension;
    } else {
      return;
    }
    final clamped = target.clamp(position.minScrollExtent, position.maxScrollExtent);
    if (jump || Motion.reduced(context)) {
      position.jumpTo(clamped);
    } else {
      position.animateTo(clamped, duration: Motion.overlay, curve: Motion.curve);
    }
  }

  void _typed(String text) {
    final time = parseTypedTime(text);
    setState(() {
      _unreadable = text.trim().isNotEmpty && time == null;
      if (time != null) _cursor = time;
    });
    if (time != null) _reveal();
  }

  void _move(int by) {
    final rows = _rows;
    final at = rows.indexOf(_cursor);
    setState(() => _cursor = rows[(at + by).clamp(0, rows.length - 1)]);
    _reveal();
  }

  void _pickCursor() {
    if (!_unreadable) _pick(_cursor);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final words = MaterialLocalizations.of(context);
    final height = _rowHeight(context);
    final rows = _rows;
    OutlineInputBorder outline(Color colour, [double width = 1]) => OutlineInputBorder(
      borderRadius: BorderRadius.circular(Space.radius),
      borderSide: BorderSide(color: colour, width: width),
    );
    final touch = isTouch(context);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.arrowDown): () => _move(1),
        const SingleActivator(LogicalKeyboardKey.arrowUp): () => _move(-1),
        const SingleActivator(LogicalKeyboardKey.enter): _pickCursor,
      },
      // Where the field waits for a tap, this holds the focus so a keyboard still works.
      child: Focus(
        autofocus: touch,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Semantics(
              label: 'Type a time',
              child: TextField(
                controller: _field,
                autofocus: !touch,
                keyboardType: TextInputType.datetime,
                textInputAction: TextInputAction.done,
                onChanged: _typed,
                onSubmitted: (_) => _pickCursor(),
                style: TextStyle(fontSize: Font.uiFor(context), color: palette.text),
                cursorColor: palette.accent,
                decoration: InputDecoration(
                  isDense: true,
                  filled: true,
                  fillColor: palette.raised,
                  hintText: 'Type a time, like 9:30',
                  hintStyle: TextStyle(fontSize: Font.uiFor(context), color: palette.faint),
                  contentPadding: EdgeInsets.symmetric(
                    horizontal: Space.md,
                    vertical: isPhone(context) ? Space.md : Space.snug,
                  ),
                  enabledBorder: outline(_unreadable ? palette.error : palette.fieldLine),
                  focusedBorder: outline(_unreadable ? palette.error : palette.focus, 2),
                ),
              ),
            ),
            if (_unreadable)
              Semantics(
                liveRegion: true,
                child: Padding(
                  padding: const EdgeInsets.only(top: Space.xs),
                  child: Text(
                    'Try 9:30, 930 or 2:30 pm.',
                    style: TextStyle(fontSize: Font.small, color: palette.error),
                  ),
                ),
              ),
            const SizedBox(height: Space.sm),
            SizedBox(
              height: height * (isPhone(context) ? math.min(_shownRows, 5.5) : _shownRows),
              child: ListView.builder(
                controller: _scroll,
                itemExtent: height,
                itemCount: rows.length,
                itemBuilder: (context, at) {
                  final time = rows[at];
                  return _TimeRow(
                    words: words.formatTimeOfDay(
                      TimeOfDay(
                        hour: int.parse(time.substring(0, 2)),
                        minute: int.parse(time.substring(3)),
                      ),
                    ),
                    selected: time == _selected,
                    cursor: time == _cursor && !_unreadable,
                    onPicked: () => _pick(time),
                  );
                },
              ),
            ),
            if (widget.onCleared != null) ...[
              const SizedBox(height: Space.sm),
              Align(
                alignment: Alignment.centerRight,
                child: LabelButton('Clear', onPressed: widget.onCleared),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _TimeRow extends StatefulWidget {
  const _TimeRow({
    required this.words,
    required this.selected,
    required this.cursor,
    required this.onPicked,
  });

  final String words;
  // The time the field holds now; ticked.
  final bool selected;
  // The time Enter would pick.
  final bool cursor;
  final VoidCallback onPicked;

  @override
  State<_TimeRow> createState() => _TimeRowState();
}

class _TimeRowState extends State<_TimeRow> {
  var _hovered = false;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      button: true,
      selected: widget.selected,
      label: widget.words,
      onTap: widget.onPicked,
      excludeSemantics: true,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: widget.onPicked,
          child: AnimatedContainer(
            duration: Motion.colourFor(context),
            curve: Motion.curve,
            padding: const EdgeInsets.symmetric(horizontal: Space.sm),
            alignment: Alignment.centerLeft,
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(Space.radius),
              color: widget.cursor
                  ? palette.selected
                  : _hovered
                  ? palette.hover
                  : palette.hover.withAlpha(0),
            ),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    widget.words,
                    style: TextStyle(
                      fontSize: Font.uiFor(context),
                      fontWeight: widget.selected ? FontWeight.w600 : FontWeight.w400,
                      color: widget.selected ? palette.accentText : palette.text,
                    ),
                  ),
                ),
                if (widget.selected) Icon(AppIcons.chosen, size: 15, color: palette.accent),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
