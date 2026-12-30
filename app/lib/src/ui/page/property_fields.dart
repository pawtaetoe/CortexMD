// The property bar's values (the React app's PropertyBar): status as a tinted chip chosen
// from a menu, tags as chips with a field for more, and dates and times in the platform's
// pickers; a page's own properties as typed text, chips from their choices, or a box. An
// emptied value removes its key; a value the Calendar can't read says so.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../calendar/calendar_dates.dart';
import '../../folder/property_types.dart';
import '../kit/app_date_picker.dart';
import '../kit/app_icons.dart';
import '../kit/app_time_picker.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import '../layout.dart';

// The statuses offered, as React's STATUSES.
const statuses = {
  'active': 'Active',
  'review': 'Review',
  'backlog': 'Backlog',
  'done': 'Done',
  'archived': 'Archived',
};

// A status's chip colours; the word always shows, so the tint never carries it alone.
Tone statusTone(Palette palette, String status) {
  final tones = palette.tones;
  return switch (status) {
    'review' => tones.amber,
    'done' => tones.green,
    _ => tones.neutral,
  };
}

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
    final tone = statusTone(Palette.of(context), status);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: Space.tight, vertical: 1),
      decoration: BoxDecoration(
        color: tone.fill,
        borderRadius: BorderRadius.circular(Space.radiusMark),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Container(
            width: 6,
            height: 6,
            decoration: BoxDecoration(color: tone.ink.withAlpha(204), shape: BoxShape.circle),
          ),
          const SizedBox(width: 6),
          Flexible(
            child: Text(
              label,
              style: TextStyle(fontSize: Font.small, color: tone.ink),
            ),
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
    this.onLeft,
    this.autofocus = false,
    this.focusNode,
  });

  final List<String> tags;
  final ValueChanged<List<String>> onChanged;
  // Told of the tags as the field goes with one still typed in it; the tree is locked then.
  final ValueChanged<List<String>>? onLeft;
  final bool autofocus;
  // The field's focus, for the page menu to put the keyboard there; its own by default.
  final FocusNode? focusNode;

  @override
  State<TagsField> createState() => _TagsFieldState();
}

class _TagsFieldState extends State<TagsField> {
  final _text = TextEditingController();
  late final _focus = (widget.focusNode ?? FocusNode())..onKeyEvent = _key;
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    _focus.addListener(_left);
    _lifecycle = AppLifecycleListener(onHide: _add);
  }

  void _left() {
    if (!_focus.hasFocus) _add();
  }

  @override
  void dispose() {
    final tags = _with(_text.text.split(','));
    if (tags.length != _tags.length) widget.onLeft?.call(tags);
    _lifecycle.dispose();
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
    final tags = _with(parts);
    _text.text = rest;
    if (tags.length != _tags.length) _change(tags);
  }

  // The tags, then those of `typed` that are new.
  List<String> _with(List<String> typed) {
    final tags = [..._tags];
    for (final part in typed) {
      final tag = part.trim();
      if (tag.isNotEmpty && !tags.contains(tag)) tags.add(tag);
    }
    return tags;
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
      // None at the right: a phone has little room for a tag beside its ×.
      padding: const EdgeInsets.only(left: Space.sm, top: 3, bottom: 3),
      child: Wrap(
        spacing: 4,
        runSpacing: 4,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          for (final (at, tag) in widget.tags.indexed)
            TagChip(tag: tag, onRemove: () => _remove(at)),
          IntrinsicWidth(
            child: ConstrainedBox(
              constraints: BoxConstraints(minWidth: 80, minHeight: minHit(context)),
              child: Semantics(
                label: 'Tags',
                child: TextField(
                  controller: _text,
                  focusNode: _focus,
                  autofocus: widget.autofocus,
                  textAlignVertical: TextAlignVertical.center,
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
    final palette = Palette.of(context);
    return Container(
      padding: EdgeInsets.only(
        left: Space.tight,
        right: onRemove == null ? Space.tight : 1,
        top: 1,
        bottom: 1,
      ),
      decoration: BoxDecoration(
        border: Border.all(color: palette.outline),
        borderRadius: BorderRadius.circular(Space.radiusMark),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          // Whole, on more lines where one is too narrow, as tags can differ only at their ends.
          Flexible(
            child: Text(
              tag,
              style: TextStyle(fontSize: Font.small, color: palette.text),
            ),
          ),
          if (onRemove != null)
            Pressable(
              onPressed: onRemove,
              label: 'Remove tag $tag',
              radius: 4,
              padding: const EdgeInsets.symmetric(horizontal: 3, vertical: 1),
              child: Icon(AppIcons.remove, size: 12, color: palette.muted),
            ),
        ],
      ),
    );
  }
}

// Choices as outlined chips, as tags show.
class ChoiceChips extends StatelessWidget {
  const ChoiceChips({super.key, required this.picked});

  final List<String> picked;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: 4,
    runSpacing: 4,
    children: [for (final choice in picked) TagChip(tag: choice)],
  );
}

// A select's or multi-select's value: its chips, and a menu of the choices, each picked one
// ticked. A select takes the choice picked; a multi-select adds or takes it out. "Clear"
// empties it; "Edit choices…" opens the property.
class ChoiceField extends StatelessWidget {
  const ChoiceField({
    super.key,
    required this.label,
    required this.choices,
    required this.picked,
    required this.many,
    required this.onChanged,
    this.onEditChoices,
  });

  final String label;
  final List<String> choices;
  final List<String> picked;
  final bool many;
  final ValueChanged<Object?> onChanged;
  final VoidCallback? onEditChoices;

  @override
  Widget build(BuildContext context) {
    final shown = picked.join(', ');
    return _Field(
      label: '$label: ${shown.isEmpty ? 'empty' : shown}. Change $label',
      onPressed: (anchor) => showChoices(
        anchor,
        choices: choices,
        picked: picked,
        many: many,
        onChanged: onChanged,
        onEditChoices: onEditChoices,
      ),
      child: picked.isEmpty ? const _Empty() : ChoiceChips(picked: picked),
    );
  }
}

// The choices under `anchor`, the picked ones ticked (with any picked that are no longer a
// choice); a multi-select's pick adds or takes one out.
Future<void> showChoices(
  BuildContext anchor, {
  required List<String> choices,
  required List<String> picked,
  required bool many,
  required ValueChanged<Object?> onChanged,
  VoidCallback? onEditChoices,
}) => showMenuFrom(anchor, [
  for (final choice in {...choices, ...picked})
    MenuEntry(
      choice,
      () => onChanged(many ? toggled(picked, choice) : choice),
      checked: picked.contains(choice),
    ),
  if (choices.isEmpty) MenuEntry('No choices yet', () {}, enabled: false),
  null,
  if (picked.isNotEmpty) MenuEntry('Clear', () => onChanged(null)),
  if (onEditChoices != null) MenuEntry('Edit choices…', onEditChoices),
]);

// `text` with the caret after it, for a field whose value changed elsewhere.
TextEditingValue textAtEnd(String text) => TextEditingValue(
  text: text,
  selection: TextSelection.collapsed(offset: text.length),
);

// A text, number or URL value typed in place; kept on Enter or on leaving the field. A number
// that doesn't read as one isn't kept, and `onProblem` says why, then null once the text is
// back to the saved value.
class TypedField extends StatefulWidget {
  const TypedField({
    super.key,
    required this.label,
    required this.value,
    required this.type,
    required this.onChanged,
    required this.onProblem,
    this.onLeft,
    this.autofocus = false,
    this.focusNode,
  });

  final String label;
  final String value;
  final PropertyType type;
  final ValueChanged<Object?> onChanged;
  final ValueChanged<String?> onProblem;
  // Told what was typed and not kept yet as the field goes; the tree is locked then.
  final ValueChanged<Typed>? onLeft;
  final bool autofocus;
  final FocusNode? focusNode;

  @override
  State<TypedField> createState() => _TypedFieldState();
}

class _TypedFieldState extends State<TypedField> {
  late final _text = TextEditingController(text: widget.value);
  late final _focus = widget.focusNode ?? FocusNode();
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    _focus.addListener(_left);
    _lifecycle = AppLifecycleListener(onHide: _keep);
  }

  // A value changed elsewhere shows, unless it is being typed over.
  @override
  void didUpdateWidget(TypedField old) {
    super.didUpdateWidget(old);
    if (widget.value == old.value || (_focus.hasFocus && _text.text != old.value)) return;
    _text.value = textAtEnd(widget.value);
  }

  @override
  void dispose() {
    if (_typed() case final typed?) widget.onLeft?.call(typed);
    _lifecycle.dispose();
    _focus.removeListener(_left);
    if (widget.focusNode == null) _focus.dispose();
    _text.dispose();
    super.dispose();
  }

  void _left() {
    if (!_focus.hasFocus) _keep();
  }

  void _keep() {
    final typed = _typed();
    if (typed == null || typed.problem != null) return widget.onProblem(typed?.problem);
    widget.onChanged(typed.value);
  }

  // What was typed over the saved value; null when it stands for the same.
  Typed? _typed() {
    final text = _text.text.trim();
    final saved = widget.value.trim();
    if (text == saved) return null;
    if (widget.type != PropertyType.number) {
      return (value: text.isEmpty ? null : text, problem: null);
    }
    final typed = typedNumber(text);
    return typed.value != null && typed.value == numberOf(saved) ? null : typed;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final type = widget.type;
    return Semantics(
      label: widget.label,
      child: TextField(
        controller: _text,
        focusNode: _focus,
        autofocus: widget.autofocus,
        keyboardType: switch (type) {
          PropertyType.number => const TextInputType.numberWithOptions(decimal: true, signed: true),
          PropertyType.url => TextInputType.url,
          _ => TextInputType.text,
        },
        autocorrect: type == PropertyType.text,
        enableSuggestions: type == PropertyType.text,
        style: TextStyle(fontSize: Font.ui, color: palette.text),
        cursorColor: palette.text,
        onSubmitted: (_) => _keep(),
        decoration: InputDecoration(
          isDense: true,
          hintText: 'Empty',
          hintStyle: TextStyle(fontSize: Font.ui, color: palette.faint),
          border: InputBorder.none,
          contentPadding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 7),
        ),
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
      // By minutes, as text puts `9:30` after `10:00`.
      final min? when kind == DateKind.time => minutesOf(value)! <= (minutesOf(min) ?? -1),
      final min? => value.compareTo(min) < 0,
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
              padding: const EdgeInsets.only(left: Space.sm, bottom: Space.xxs),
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

// A date or time picked in the app's picker, in the look of a text field: the locale's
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
            // Over the fill, which would hide it.
            position: DecorationPosition.foreground,
            decoration: BoxDecoration(
              border: Border.all(color: palette.border),
              borderRadius: BorderRadius.circular(Space.radius),
            ),
            child: Pressable(
              onPressed: () async {
                final picked = await pickDateValue(
                  context,
                  kind: kind,
                  label: label,
                  value: value,
                  min: min,
                  onCleared: value.isEmpty ? null : onCleared,
                );
                if (picked != null) onChanged(picked);
              },
              label: '$label: ${shown.isEmpty ? 'empty' : shown}. Change $label',
              fill: palette.raised,
              padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.snug),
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
                      kind == DateKind.date ? AppIcons.date : AppIcons.time,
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
            child: Icon(AppIcons.remove, size: 15, color: palette.muted),
          ),
      ],
    );
  }
}

bool _fitsKind(DateKind kind, String value) => kind == DateKind.date ? isDay(value) : isTime(value);

// A date or time in the locale's words; one that isn't a real date or time as written.
String dateWords(BuildContext context, DateKind kind, String value) {
  if (!_fitsKind(kind, value)) return value;
  final words = MaterialLocalizations.of(context);
  if (kind == DateKind.date) {
    final day = dayToUtc(value);
    return '${words.formatShortMonthDay(day)}, ${words.formatYear(day)}';
  }
  final minutes = minutesOf(value)!;
  return words.formatTimeOfDay(TimeOfDay(hour: minutes ~/ 60, minute: minutes % 60));
}

// The app's date or time picker over `value` (else `min`, else today or 9:00); the value
// picked as `YYYY-MM-DD` or `HH:MM`, null when closed without one. `onCleared` adds a Clear
// button.
Future<String?> pickDateValue(
  BuildContext context, {
  required DateKind kind,
  required String label,
  required String value,
  String? min,
  VoidCallback? onCleared,
}) {
  final held = _fitsKind(kind, value) ? value : null;
  return kind == DateKind.date
      ? showAppDatePicker(context, label: label, value: held, start: min, onCleared: onCleared)
      : showAppTimePicker(context, label: label, value: held, onCleared: onCleared);
}
