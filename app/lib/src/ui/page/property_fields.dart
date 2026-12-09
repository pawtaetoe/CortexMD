// The property bar's values (the React app's PropertyBar): status as a tinted chip chosen
// from a menu, tags as chips with a field for more, and dates and times in the platform's
// pickers. An emptied value removes its key; a value the Calendar can't read says so.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../calendar/calendar_dates.dart';
import '../popup.dart';
import '../pressable.dart';
import '../tokens.dart';

// The statuses offered, as React's STATUSES.
const statuses = {
  'active': 'Active',
  'review': 'Review',
  'backlog': 'Backlog',
  'done': 'Done',
  'archived': 'Archived',
};

// A status's chip colours, as React's STATUS_TONES; the word always shows, so the tint never
// carries it alone.
({Color fill, Color ink}) statusTone(String status, {required bool dark}) => switch (status) {
  'active' =>
    dark
        ? (fill: const Color(0x800C4A6E), ink: const Color(0xFFBAE6FD))
        : (fill: const Color(0xFFE0F2FE), ink: const Color(0xFF075985)),
  'review' =>
    dark
        ? (fill: const Color(0x6678350F), ink: const Color(0xFFFDE68A))
        : (fill: const Color(0xFFFEF3C7), ink: const Color(0xFF78350F)),
  'done' =>
    dark
        ? (fill: const Color(0x66064E3B), ink: const Color(0xFFA7F3D0))
        : (fill: const Color(0xFFD1FAE5), ink: const Color(0xFF065F46)),
  'archived' =>
    dark ? (fill: Hue.stone800, ink: Hue.stone400) : (fill: Hue.stone100, ink: Hue.stone500),
  _ =>
    dark
        ? (fill: const Color(0x9944403C), ink: Hue.stone200)
        : (fill: const Color(0xB3E7E5E4), ink: Hue.stone700),
};

bool _dark(BuildContext context) => MediaQuery.platformBrightnessOf(context) == Brightness.dark;

// The quiet field a value sits in: a soft fill under the pointer and the focus ring.
class _Field extends StatelessWidget {
  const _Field({required this.label, required this.onPressed, required this.child});

  final String label;
  // Given the field's own context, which a menu opens under.
  final void Function(BuildContext anchor) onPressed;
  final Widget child;

  // Hugs its value.
  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.centerLeft,
    child: Builder(
      builder: (anchor) => Pressable(
        onPressed: () => onPressed(anchor),
        label: label,
        padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 5),
        child: child,
      ),
    ),
  );
}

class _Empty extends StatelessWidget {
  const _Empty();

  @override
  Widget build(BuildContext context) => Text(
    'Empty',
    style: TextStyle(fontSize: Font.ui, color: Palette.of(context).faint),
  );
}

// The status as a chip; pressing it lists the statuses, the current one checked.
class StatusField extends StatelessWidget {
  const StatusField({super.key, required this.value, required this.onChanged});

  final String value;
  final ValueChanged<String> onChanged;

  @override
  Widget build(BuildContext context) {
    final shown = statuses[value] ?? value;
    return _Field(
      label: 'Status: ${shown.isEmpty ? 'empty' : shown}. Change status',
      onPressed: (anchor) => showStatusChoices(anchor, value, onChanged),
      child: shown.isEmpty ? const _Empty() : StatusChip(status: value, label: shown),
    );
  }
}

// The statuses under `anchor`, `value` checked.
Future<void> showStatusChoices(BuildContext anchor, String value, ValueChanged<String> onChanged) =>
    showMenuFrom(anchor, [
      for (final MapEntry(:key, value: label) in statuses.entries)
        MenuEntry(label, () => onChanged(key), checked: key == value),
    ]);

class StatusChip extends StatelessWidget {
  const StatusChip({super.key, required this.status, required this.label});

  final String status;
  final String label;

  @override
  Widget build(BuildContext context) {
    final tone = statusTone(status, dark: _dark(context));
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
      decoration: BoxDecoration(color: tone.fill, borderRadius: BorderRadius.circular(5)),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Container(
            width: 6,
            height: 6,
            decoration: BoxDecoration(color: tone.ink.withAlpha(204), shape: BoxShape.circle),
          ),
          const SizedBox(width: 6),
          Text(
            label,
            style: TextStyle(fontSize: Font.small, color: tone.ink),
          ),
        ],
      ),
    );
  }
}

// Tags as chips, each with its remove button, then a field: Enter or a comma adds the tag
// typed, Backspace in the empty field takes the last one off.
class TagsField extends StatefulWidget {
  const TagsField({
    super.key,
    required this.tags,
    required this.onChanged,
    this.autofocus = false,
    this.focusNode,
  });

  final List<String> tags;
  final ValueChanged<List<String>> onChanged;
  final bool autofocus;
  // The field's focus, for the page menu to put the keyboard there; its own by default.
  final FocusNode? focusNode;

  @override
  State<TagsField> createState() => _TagsFieldState();
}

class _TagsFieldState extends State<TagsField> {
  final _text = TextEditingController();
  late final _focus = (widget.focusNode ?? FocusNode())..onKeyEvent = _key;

  @override
  void initState() {
    super.initState();
    _focus.addListener(_left);
  }

  void _left() {
    if (!_focus.hasFocus) _add();
  }

  @override
  void dispose() {
    _text.dispose();
    _focus.removeListener(_left);
    if (widget.focusNode == null) _focus.dispose();
    super.dispose();
  }

  // The tags as last changed here, until the bar shows them back.
  List<String>? _sent;

  List<String> get _tags => _sent ?? widget.tags;

  @override
  void didUpdateWidget(TagsField old) {
    super.didUpdateWidget(old);
    _sent = null;
  }

  void _change(List<String> tags) {
    _sent = tags;
    widget.onChanged(tags);
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent || _text.value.composing.isValid) return KeyEventResult.ignored;
    if (event.logicalKey == LogicalKeyboardKey.backspace &&
        _text.text.isEmpty &&
        _tags.isNotEmpty) {
      _change(_tags.sublist(0, _tags.length - 1));
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  // Adds the tags typed before the last comma, or all of the text with `all`; what follows
  // the last comma stays to be typed on.
  void _add({bool all = true}) {
    final parts = _text.text.split(',');
    final rest = all ? '' : parts.removeLast();
    final tags = [..._tags];
    for (final part in parts) {
      final tag = part.trim();
      if (tag.isNotEmpty && !tags.contains(tag)) tags.add(tag);
    }
    _text.text = rest;
    if (tags.length != _tags.length) _change(tags);
  }

  void _remove(int at) {
    _change([..._tags]..removeAt(at));
    // The chip pressed is gone, so the keyboard stays in the tag field.
    _focus.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 3),
      child: Wrap(
        spacing: 4,
        runSpacing: 4,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          for (final (at, tag) in widget.tags.indexed)
            TagChip(tag: tag, onRemove: () => _remove(at)),
          IntrinsicWidth(
            child: ConstrainedBox(
              constraints: const BoxConstraints(minWidth: 80),
              child: TextField(
                controller: _text,
                focusNode: _focus,
                autofocus: widget.autofocus,
                style: TextStyle(fontSize: Font.ui, color: palette.text),
                cursorColor: palette.text,
                onChanged: (text) {
                  if (text.contains(',')) _add(all: false);
                },
                onSubmitted: (_) {
                  _add();
                  _focus.requestFocus();
                },
                decoration: InputDecoration(
                  isDense: true,
                  hintText: widget.tags.isEmpty ? 'Empty' : 'Add tag',
                  hintStyle: TextStyle(fontSize: Font.ui, color: palette.faint),
                  border: InputBorder.none,
                  contentPadding: const EdgeInsets.symmetric(vertical: 3),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class TagChip extends StatelessWidget {
  const TagChip({super.key, required this.tag, this.onRemove});

  final String tag;
  // None for a page that can't change.
  final VoidCallback? onRemove;

  @override
  Widget build(BuildContext context) {
    final tone = statusTone('backlog', dark: _dark(context));
    return Container(
      padding: EdgeInsets.only(left: 6, right: onRemove == null ? 6 : 1, top: 1, bottom: 1),
      decoration: BoxDecoration(color: tone.fill, borderRadius: BorderRadius.circular(5)),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            tag,
            style: TextStyle(fontSize: Font.small, color: tone.ink),
          ),
          if (onRemove != null)
            Pressable(
              onPressed: onRemove,
              label: 'Remove tag $tag',
              radius: 4,
              padding: const EdgeInsets.symmetric(horizontal: 3, vertical: 1),
              child: Icon(Icons.close, size: 12, color: tone.ink.withAlpha(180)),
            ),
        ],
      ),
    );
  }
}

// What a date or time field holds.
enum DateKind { date, time }

// A date (`YYYY-MM-DD`) or time (`HH:MM`) set with the platform's picker; `min` the earliest
// the Calendar keeps (an end date not before the start, an end time after it).
class DateField extends StatelessWidget {
  const DateField({
    super.key,
    required this.kind,
    required this.label,
    required this.value,
    required this.onChanged,
    this.min,
  });

  final DateKind kind;
  final String label;
  final String value;
  final String? min;
  final ValueChanged<String> onChanged;

  bool get _fits => kind == DateKind.date ? isDay(value) : isTime(value);

  // Why the Calendar skips it, in words; null when it reads it.
  String? get problem {
    if (value.isEmpty) return null;
    final word = kind == DateKind.date ? 'date' : 'time';
    if (!_fits) return '“$value” isn’t a $word, so the Calendar skips it.';
    final early = switch (min) {
      final min? => kind == DateKind.time ? value.compareTo(min) <= 0 : value.compareTo(min) < 0,
      null => false,
    };
    if (early) {
      return '${kind == DateKind.time ? 'Not after' : 'Before'} the start, so the Calendar skips it.';
    }
    return null;
  }

  Future<void> _pick(BuildContext context) async {
    final picked = await pickDateValue(context, kind: kind, label: label, value: value, min: min);
    if (picked != null) onChanged(picked);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = dateWords(context, kind, value);
    final problem = this.problem;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _Field(
          label: '$label: ${shown.isEmpty ? 'empty' : shown}. Change $label',
          onPressed: (_) => _pick(context),
          child: shown.isEmpty
              ? const _Empty()
              : Text(
                  shown,
                  style: TextStyle(fontSize: Font.ui, color: palette.text),
                ),
        ),
        if (problem != null)
          Semantics(
            liveRegion: true,
            child: Padding(
              padding: const EdgeInsets.only(left: Space.sm, bottom: 2),
              child: Text(
                problem,
                style: TextStyle(fontSize: Font.small, color: palette.attention),
              ),
            ),
          ),
      ],
    );
  }
}

// A date or time picked in the platform's picker, in the look of a text field: the locale's
// words, or `empty` before one is picked. `onCleared` adds a button that empties it again.
class PickerField extends StatelessWidget {
  const PickerField({
    super.key,
    required this.kind,
    required this.label,
    required this.value,
    required this.onChanged,
    this.onCleared,
    this.min,
    this.empty = 'None',
  });

  final DateKind kind;
  final String label;
  final String value;
  final ValueChanged<String> onChanged;
  final VoidCallback? onCleared;
  final String? min;
  final String empty;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = dateWords(context, kind, value);
    return Row(
      children: [
        Expanded(
          child: DecoratedBox(
            decoration: BoxDecoration(
              border: Border.all(color: palette.border),
              borderRadius: BorderRadius.circular(Space.radiusSm),
            ),
            child: Pressable(
              onPressed: () async {
                final picked = await pickDateValue(
                  context,
                  kind: kind,
                  label: label,
                  value: value,
                  min: min,
                );
                if (picked != null) onChanged(picked);
              },
              label: '$label: ${shown.isEmpty ? 'empty' : shown}. Change $label',
              fill: palette.raised,
              padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: 10),
              child: ExcludeSemantics(
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        shown.isEmpty ? empty : shown,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: Font.ui,
                          color: shown.isEmpty ? palette.muted : palette.text,
                        ),
                      ),
                    ),
                    Icon(
                      kind == DateKind.date ? Icons.calendar_today_outlined : Icons.schedule,
                      size: 15,
                      color: palette.muted,
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
        if (onCleared != null && value.isNotEmpty)
          Pressable(
            onPressed: onCleared,
            label: 'Clear $label',
            padding: const EdgeInsets.all(Space.sm),
            child: Icon(Icons.close, size: 15, color: palette.muted),
          ),
      ],
    );
  }
}

String _two(int value) => value.toString().padLeft(2, '0');

bool _fitsKind(DateKind kind, String value) => kind == DateKind.date ? isDay(value) : isTime(value);

// A date or time in the locale's words; one that isn't a real date or time as written.
String dateWords(BuildContext context, DateKind kind, String value) {
  if (!_fitsKind(kind, value)) return value;
  final words = MaterialLocalizations.of(context);
  if (kind == DateKind.date) {
    final day = dayToUtc(value);
    return '${words.formatShortMonthDay(day)}, ${words.formatYear(day)}';
  }
  return words.formatTimeOfDay(
    TimeOfDay(hour: int.parse(value.substring(0, 2)), minute: int.parse(value.substring(3))),
  );
}

// The platform's date or time picker over `value` (else `min`, else today or 9:00); the value
// picked as `YYYY-MM-DD` or `HH:MM`, null when cancelled.
Future<String?> pickDateValue(
  BuildContext context, {
  required DateKind kind,
  required String label,
  required String value,
  String? min,
}) async {
  final fits = _fitsKind(kind, value);
  if (kind == DateKind.date) {
    final picked = await showDatePicker(
      context: context,
      initialDate: fits ? dayToUtc(value) : dayToUtc(min ?? todayDay()),
      firstDate: DateTime.utc(1),
      // Years past 9999 aren't `YYYY-MM-DD`.
      lastDate: DateTime.utc(9999, 12, 31),
      helpText: label,
    );
    return picked == null ? null : dayOf(picked);
  }
  final parts = (fits ? value : '09:00').split(':');
  final picked = await showTimePicker(
    context: context,
    initialTime: TimeOfDay(hour: int.parse(parts[0]), minute: int.parse(parts[1])),
    helpText: label,
  );
  return picked == null ? null : '${_two(picked.hour)}:${_two(picked.minute)}';
}
