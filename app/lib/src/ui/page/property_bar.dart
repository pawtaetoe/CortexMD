// The page's properties under its title (the React app's PropertyBar): tags as chips, dates
// and times in the platform's pickers, and status from a menu, each saved with the body.
// app-core edits the frontmatter and refuses a value of the wrong shape, which shows under
// the field. A page whose frontmatter can't be read says so instead.
import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../editor/note_saver.dart';
import '../../rust/api/app.dart';
import '../pressable.dart';
import '../tokens.dart';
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
  const PropertyBar({super.key, required this.saver, this.editable = true});

  final NoteSaver saver;
  // A page that can't change shows its values with nothing to add or remove.
  final bool editable;

  @override
  State<PropertyBar> createState() => _PropertyBarState();
}

class _PropertyBarState extends State<PropertyBar> {
  // Properties added here but not given a value yet.
  final _adding = <String>{};
  // What app-core refused, by key.
  final _problems = <String, String>{};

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
              'This note’s properties can’t be edited here because its frontmatter can’t be read. '
              'Fix the YAML at the top of the file to edit them.',
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
          );
        }
        final shown = [
          for (final key in _offered.keys)
            if (properties.containsKey(key) || _adding.contains(key)) key,
        ];
        final missing = [
          for (final MapEntry(:key, value: offer) in _offered.entries)
            if (!shown.contains(key) &&
                (offer.requires == null || _has(properties, offer.requires!)))
              key,
        ];
        return Padding(
          padding: const EdgeInsets.only(bottom: Space.lg),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              for (final key in shown)
                _PropertyRow(
                  key: ValueKey(key),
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
                height: 32,
                child: Row(
                  children: [
                    Icon(offer.icon, size: 15, color: palette.muted),
                    const SizedBox(width: Space.sm),
                    Flexible(
                      child: Text(
                        offer.label,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: Font.ui, color: palette.muted),
                      ),
                    ),
                  ],
                ),
              ),
              Expanded(child: child),
              if (onRemove != null)
                Pressable(
                  onPressed: onRemove,
                  label: 'Remove ${offer.label}',
                  padding: const EdgeInsets.all(8),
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
        padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: 4),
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
