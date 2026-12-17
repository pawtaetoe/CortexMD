// The page's properties under its title (the React app's PropertyBar): tags as chips, dates
// and times in the platform's pickers, and status from a menu, each saved with the body. The
// page menu's Properties and Add property open the same choices, pickers and fields here.
// app-core edits the frontmatter and refuses a value of the wrong shape, which shows under
// the field. A page whose frontmatter can't be read says so instead.
import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../editor/note_saver.dart';
import '../../rust/api/app.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'property_fields.dart';

// A property the bar offers: its label and icon, and the key it needs a value for first.
typedef _Offer = ({String label, IconData icon, String? requires});

// In order, as React's OPTIONAL_PROPERTIES.
const Map<String, _Offer> _offered = {
  'status': (label: 'Status', icon: Icons.adjust, requires: null),
  'tags': (label: 'Tags', icon: Icons.sell_outlined, requires: null),
  'date': (label: 'Date', icon: Icons.calendar_today_outlined, requires: null),
  'end': (label: 'End date', icon: Icons.calendar_today_outlined, requires: 'date'),
  'time': (label: 'Time', icon: Icons.schedule, requires: 'date'),
  'end_time': (label: 'End time', icon: Icons.schedule, requires: 'time'),
};

// A plain value as text; lists and maps are left to the Markdown source.
String _scalar(Object? value) => switch (value) {
  String() || num() || bool() => '$value',
  _ => '',
};

// A missing or non-list `tags` reads as no tags.
List<String> _tagsOf(Object? value) => switch (value) {
  List() => [
    for (final tag in value)
      if (_scalar(tag).isNotEmpty) _scalar(tag),
  ],
  String() when value.isNotEmpty => [value],
  _ => const [],
};

bool _has(Map<String, Object?> properties, String key) =>
    key == 'tags' ? _tagsOf(properties[key]).isNotEmpty : _scalar(properties[key]).isNotEmpty;

String propertyLabel(String key) => _offered[key]!.label;

// The properties a page shows (those it has, and those being added), then those it can add:
// End date and Time once it has a date, End time once it has a time.
({List<String> shown, List<String> missing}) offeredProperties(
  Map<String, Object?> properties, {
  Set<String> adding = const {},
}) {
  final shown = [
    for (final key in _offered.keys)
      if (properties.containsKey(key) || adding.contains(key)) key,
  ];
  return (
    shown: shown,
    missing: [
      for (final MapEntry(:key, value: offer) in _offered.entries)
        if (!shown.contains(key) && (offer.requires == null || _has(properties, offer.requires!)))
          key,
    ],
  );
}

// A property's value in words, '' when empty: a status's name, the tags, a date or time in
// the locale's words.
String propertyWords(BuildContext context, String key, Object? value) => switch (key) {
  'status' => statuses[_scalar(value)] ?? _scalar(value),
  'tags' => _tagsOf(value).join(', '),
  'time' || 'end_time' => dateWords(context, DateKind.time, _scalar(value)),
  _ => dateWords(context, DateKind.date, _scalar(value)),
};

// The earliest value `key` may hold for the Calendar to keep it (React's dateMinimum).
String? _minimum(Map<String, Object?> properties, String key) {
  String? fitting(String name, bool Function(String) fits) {
    final value = _scalar(properties[name]);
    return fits(value) ? value : null;
  }

  final date = fitting('date', isDay);
  if (key == 'end') return date;
  final end = fitting('end', isDay);
  if (key == 'end_time' && !(date != null && end != null && end.compareTo(date) > 0)) {
    return fitting('time', isTime);
  }
  return null;
}

class PropertyBar extends StatefulWidget {
  const PropertyBar({super.key, required this.saver, this.editable = true, this.asked});

  final NoteSaver saver;
  // A page that can't change shows its values with nothing to add or remove.
  final bool editable;
  // A property the page menu asked to change (adding it first if missing), by page.
  final ValueNotifier<({String path, String key})?>? asked;

  @override
  State<PropertyBar> createState() => _PropertyBarState();
}

class _PropertyBarState extends State<PropertyBar> {
  // Properties added here but not given a value yet.
  final _adding = <String>{};
  // What app-core refused, by key.
  final _problems = <String, String>{};
  // Each row, for the menus and pickers the page menu opens there.
  final _rows = <String, GlobalKey>{};
  final _tagsFocus = FocusNode(debugLabel: 'tags');

  @override
  void initState() {
    super.initState();
    widget.asked?.addListener(_askedChanged);
    // Asked for before the page showed.
    WidgetsBinding.instance.addPostFrameCallback((_) => _askedChanged());
  }

  @override
  void dispose() {
    widget.asked?.removeListener(_askedChanged);
    _tagsFocus.dispose();
    super.dispose();
  }

  // Shows the property asked for, then opens its choices, its picker or its field.
  void _askedChanged() {
    final asked = widget.asked;
    final wanted = asked?.value;
    if (!mounted || !widget.editable || wanted == null || wanted.path != widget.saver.path) {
      return;
    }
    asked!.value = null;
    final key = wanted.key;
    if (!_offered.containsKey(key)) return;
    final properties = widget.saver.properties.value;
    if (properties == null) return;
    final added = !properties.containsKey(key);
    if (added) setState(() => _adding.add(key));
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      final row = _rows[key]?.currentContext;
      if (!mounted || row == null) return;
      await Scrollable.ensureVisible(row, alignment: 0.3);
      if (!mounted || !row.mounted) return;
      final values = widget.saver.properties.value ?? const {};
      switch (key) {
        case 'status':
          await showStatusChoices(row, _scalar(values[key]), (status) => _set(key, status));
        case 'tags':
          _tagsFocus.requestFocus();
        default:
          final picked = await pickDateValue(
            row,
            kind: key == 'time' || key == 'end_time' ? DateKind.time : DateKind.date,
            label: _offered[key]!.label,
            value: _scalar(values[key]),
            min: _minimum(values, key),
          );
          if (picked != null && mounted) _set(key, picked);
      }
    });
  }

  void _set(String key, Object? value) {
    try {
      widget.saver.setProperty(key, value);
      // Emptied, the row stays to be filled in again until it is removed.
      setState(() {
        _problems.remove(key);
        value == null ? _adding.add(key) : _adding.remove(key);
      });
    } on BridgeError catch (error) {
      setState(() => _problems[key] = error.message);
    }
  }

  void _remove(String key, Map<String, Object?> properties) {
    setState(() {
      _adding.remove(key);
      _problems.remove(key);
    });
    if (properties.containsKey(key)) widget.saver.setProperty(key, null);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<Map<String, Object?>?>(
      valueListenable: widget.saver.properties,
      builder: (context, properties, _) {
        if (properties == null) {
          return Padding(
            padding: const EdgeInsets.only(bottom: Space.lg),
            child: Text(
              'This page’s details can’t be read, so they can’t be changed here.',
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
          );
        }
        final (:shown, :missing) = offeredProperties(properties, adding: _adding);
        return Padding(
          padding: const EdgeInsets.only(bottom: Space.lg),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              for (final key in shown)
                _PropertyRow(
                  key: _rows.putIfAbsent(key, GlobalKey.new),
                  name: key,
                  problem: _problems[key],
                  onRemove: widget.editable ? () => _remove(key, properties) : null,
                  child: _field(key, properties, fresh: !properties.containsKey(key)),
                ),
              if (missing.isNotEmpty && widget.editable)
                _AddProperty(missing: missing, onAdd: (key) => setState(() => _adding.add(key))),
            ],
          ),
        );
      },
    );
  }

  Widget _field(String key, Map<String, Object?> properties, {required bool fresh}) {
    final label = _offered[key]!.label;
    return switch (key) {
      'status' => StatusField(
        value: _scalar(properties[key]),
        onChanged: (status) => _set(key, status),
      ),
      'tags' when !widget.editable => Padding(
        padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 7),
        child: Wrap(
          spacing: 4,
          runSpacing: 4,
          children: [for (final tag in _tagsOf(properties[key])) TagChip(tag: tag)],
        ),
      ),
      'tags' => TagsField(
        tags: _tagsOf(properties[key]),
        autofocus: fresh,
        focusNode: _tagsFocus,
        onChanged: (tags) => _set(key, tags.isEmpty ? null : tags),
      ),
      _ => DateField(
        kind: key == 'time' || key == 'end_time' ? DateKind.time : DateKind.date,
        label: label,
        value: _scalar(properties[key]),
        min: _minimum(properties, key),
        onChanged: (value) => _set(key, value.isEmpty ? null : value),
      ),
    };
  }
}

// A property's icon and name, then its value, then what was refused.
class _PropertyRow extends StatelessWidget {
  const _PropertyRow({
    super.key,
    required this.name,
    required this.problem,
    required this.onRemove,
    required this.child,
  });

  final String name;
  final String? problem;
  // None where the page can't change.
  final VoidCallback? onRemove;
  final Widget child;

  static const _labelWidth = 136.0;
  static const _labelHeight = 32.0;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final offer = _offered[name]!;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 1),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              SizedBox(
                width: _labelWidth,
                // At least a field's height; a larger text size wraps the name to a second line.
                child: ConstrainedBox(
                  constraints: const BoxConstraints(minHeight: _labelHeight),
                  child: Row(
                    children: [
                      Icon(offer.icon, size: 15, color: palette.muted),
                      const SizedBox(width: Space.sm),
                      Flexible(
                        child: Text(
                          offer.label,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(fontSize: Font.ui, color: palette.muted),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              Expanded(child: child),
              if (onRemove != null)
                Pressable(
                  onPressed: onRemove,
                  label: 'Remove ${offer.label}',
                  padding: const EdgeInsets.all(Space.sm),
                  child: Icon(Icons.close, size: 14, color: palette.faint),
                ),
            ],
          ),
          if (problem != null)
            Semantics(
              liveRegion: true,
              child: Padding(
                padding: const EdgeInsets.only(left: _labelWidth + Space.sm, bottom: Space.xs),
                child: Text(
                  problem!,
                  style: TextStyle(fontSize: Font.small, color: palette.error),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _AddProperty extends StatelessWidget {
  const _AddProperty({required this.missing, required this.onAdd});

  final List<String> missing;
  final ValueChanged<String> onAdd;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return MenuAnchor(
      menuChildren: [
        for (final key in missing)
          MenuItemButton(
            onPressed: () => onAdd(key),
            leadingIcon: Icon(_offered[key]!.icon, size: 15),
            child: Text(_offered[key]!.label, style: const TextStyle(fontSize: Font.ui)),
          ),
      ],
      builder: (context, menu, _) => Pressable(
        onPressed: () => menu.isOpen ? menu.close() : menu.open(),
        label: 'Add a property',
        padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.xs),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(Icons.add, size: 14, color: palette.faint),
            const SizedBox(width: Space.xs),
            Text(
              'Add a property',
              style: TextStyle(fontSize: Font.small, color: palette.faint),
            ),
          ],
        ),
      ),
    );
  }
}
