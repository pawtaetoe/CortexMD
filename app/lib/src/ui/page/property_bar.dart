// The page's properties under its title (the React app's PropertyBar): tags, dates and
// times, and status, each edited in place and saved with the body. app-core edits the
// frontmatter and refuses a value of the wrong shape, which shows under the field. A page
// whose frontmatter can't be read says so instead.
import 'package:flutter/material.dart';

import '../../editor/note_saver.dart';
import '../../rust/api/app.dart';
import '../pressable.dart';
import '../tokens.dart';

// The properties the bar offers, in order, with their labels and hints.
const _offered = {
  'tags': ('Tags', 'Comma-separated'),
  'date': ('Date', 'YYYY-MM-DD'),
  'end': ('End date', 'YYYY-MM-DD'),
  'time': ('Time', 'HH:MM'),
  'end_time': ('End time', 'HH:MM'),
  'status': ('Status', 'e.g. draft'),
};

class PropertyBar extends StatefulWidget {
  const PropertyBar({super.key, required this.saver});

  final NoteSaver saver;

  @override
  State<PropertyBar> createState() => _PropertyBarState();
}

class _PropertyBarState extends State<PropertyBar> {
  // Properties added here but not given a value yet.
  final _adding = <String>{};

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
          for (final key in _offered.keys)
            if (!shown.contains(key)) key,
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
                  value: properties[key],
                  autofocus: _adding.contains(key) && !properties.containsKey(key),
                  onSet: (value) {
                    widget.saver.setProperty(key, value);
                    setState(() => _adding.remove(key));
                  },
                  onRemove: () {
                    setState(() => _adding.remove(key));
                    if (properties.containsKey(key)) widget.saver.setProperty(key, null);
                  },
                ),
              if (missing.isNotEmpty)
                _AddProperty(missing: missing, onAdd: (key) => setState(() => _adding.add(key))),
            ],
          ),
        );
      },
    );
  }
}

// The text a property's value is edited as: tags comma-separated, the rest as they are.
String _textOf(Object? value) => switch (value) {
  null => '',
  List() => value.join(', '),
  _ => '$value',
};

Object? _valueOf(String name, String text) {
  final trimmed = text.trim();
  if (name == 'tags') {
    final tags = [
      for (final tag in trimmed.split(','))
        if (tag.trim().isNotEmpty) tag.trim(),
    ];
    return tags.isEmpty ? null : tags;
  }
  return trimmed.isEmpty ? null : trimmed;
}

class _PropertyRow extends StatefulWidget {
  const _PropertyRow({
    super.key,
    required this.name,
    required this.value,
    required this.onSet,
    required this.onRemove,
    this.autofocus = false,
  });

  final String name;
  final Object? value;
  final ValueChanged<Object?> onSet;
  final VoidCallback onRemove;
  final bool autofocus;

  @override
  State<_PropertyRow> createState() => _PropertyRowState();
}

class _PropertyRowState extends State<_PropertyRow> {
  late final _text = TextEditingController(text: _textOf(widget.value));
  final _focus = FocusNode();
  String? _problem;

  @override
  void initState() {
    super.initState();
    _focus.addListener(() {
      if (!_focus.hasFocus) _commit();
    });
  }

  @override
  void didUpdateWidget(_PropertyRow old) {
    super.didUpdateWidget(old);
    if (!_focus.hasFocus && _textOf(widget.value) != _text.text) _text.text = _textOf(widget.value);
  }

  @override
  void dispose() {
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _commit() {
    final value = _valueOf(widget.name, _text.text);
    if (_textOf(value) == _textOf(widget.value)) return;
    try {
      widget.onSet(value);
      setState(() => _problem = null);
    } on BridgeError catch (error) {
      setState(() => _problem = error.message);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final (label, hint) = _offered[widget.name]!;
    final style = TextStyle(fontSize: Font.ui, color: palette.text);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              SizedBox(
                width: 112,
                child: Text(
                  label,
                  style: TextStyle(fontSize: Font.ui, color: palette.muted),
                ),
              ),
              Expanded(
                child: TextField(
                  controller: _text,
                  focusNode: _focus,
                  autofocus: widget.autofocus,
                  style: style,
                  cursorColor: palette.text,
                  onSubmitted: (_) => _commit(),
                  decoration: InputDecoration(
                    isDense: true,
                    hintText: hint,
                    hintStyle: TextStyle(fontSize: Font.ui, color: palette.faint),
                    semanticCounterText: label,
                    border: InputBorder.none,
                    contentPadding: const EdgeInsets.symmetric(vertical: 6),
                  ),
                ),
              ),
              Pressable(
                onPressed: widget.onRemove,
                label: 'Remove $label',
                padding: const EdgeInsets.all(4),
                child: Icon(Icons.close, size: 14, color: palette.faint),
              ),
            ],
          ),
          if (_problem != null)
            Semantics(
              liveRegion: true,
              child: Padding(
                padding: const EdgeInsets.only(left: 112, bottom: Space.xs),
                child: Text(
                  _problem!,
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
            child: Text(_offered[key]!.$1, style: const TextStyle(fontSize: Font.ui)),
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
