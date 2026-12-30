// The page's properties under its title (the React app's PropertyBar): tags as chips, dates
// and times in the platform's pickers, and status from a menu, each saved with the body; then
// the properties the page's parent gives its sub-pages, each edited by its type. The page
// menu's Properties and Add property open the same choices, pickers and fields here.
// app-core edits the frontmatter and refuses a value of the wrong shape, which shows under
// the field. A page whose frontmatter can't be read says so instead.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../core/backend.dart';
import '../../editor/note_saver.dart';
import '../../folder/property_types.dart';
import '../../rust/api/app.dart';
import '../../rust/api/saved_views.dart';
import '../../rust/api/views.dart' show PropertyEdit;
import '../../state/notices.dart';
import '../../state/property_schema.dart';
import '../kit/app_checkbox.dart';
import '../kit/app_icons.dart';
import '../kit/app_select.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'property_editor.dart';
import 'property_fields.dart';

// A property the bar offers: its label and icon, and the key it needs a value for first.
typedef _Offer = ({String label, IconData icon, String? requires});

// In order, as React's OPTIONAL_PROPERTIES.
const Map<String, _Offer> _offered = {
  'status': (label: 'Status', icon: AppIcons.status, requires: null),
  'tags': (label: 'Tags', icon: AppIcons.tag, requires: null),
  'date': (label: 'Date', icon: AppIcons.date, requires: null),
  'end': (label: 'End date', icon: AppIcons.date, requires: 'date'),
  'time': (label: 'Time', icon: AppIcons.time, requires: 'date'),
  'end_time': (label: 'End time', icon: AppIcons.time, requires: 'time'),
};

// What Add a property offers last, to make a property of the parent's own.
const newPropertyKey = '';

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

// The app's own name for a key, else the page's own property's name as given.
String propertyLabel(String key) => _offered[key]?.label ?? key;

IconData _iconOf(String key, List<PropertyDefinition> defined) =>
    _offered[key]?.icon ??
    propertyTypeIcon(
      defined.where((each) => each.name == key).firstOrNull?.type ?? PropertyType.text,
    );

// The properties a page shows (those it has, and those being added), then those it can add:
// End date and Time once it has a date, End time once it has a time; then its parent's own
// properties, in their order.
({List<String> shown, List<String> missing}) offeredProperties(
  Map<String, Object?> properties, {
  Set<String> adding = const {},
  List<PropertyDefinition> defined = const [],
}) {
  final keys = [..._offered.keys, for (final each in defined) each.name];
  final shown = [
    for (final key in keys)
      if (properties.containsKey(key) || adding.contains(key)) key,
  ];
  return (
    shown: shown,
    missing: [
      for (final key in keys)
        if (!shown.contains(key) &&
            (_offered[key]?.requires == null || _has(properties, _offered[key]!.requires!)))
          key,
    ],
  );
}

// A property's value in words, '' when empty: a status's name, the tags, a date or time in
// the locale's words; a page's own property by its type.
String propertyWords(
  BuildContext context,
  String key,
  Object? value, [
  PropertyDefinition? defined,
]) => switch (defined?.type) {
  PropertyType.date => dateWords(context, DateKind.date, _scalar(value)),
  PropertyType.checkbox => value == true ? 'Checked' : 'Not checked',
  PropertyType.multiSelect => pickedOf(value).join(', '),
  null when _offered.containsKey(key) => switch (key) {
    'status' => statuses[_scalar(value)] ?? _scalar(value),
    'tags' => _tagsOf(value).join(', '),
    'time' || 'end_time' => dateWords(context, DateKind.time, _scalar(value)),
    _ => dateWords(context, DateKind.date, _scalar(value)),
  },
  _ => value is List ? pickedOf(value).join(', ') : _scalar(value),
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
  const PropertyBar({
    super.key,
    required this.saver,
    this.editable = true,
    this.asked,
    this.notices,
    this.schema,
    this.folder = '',
  });

  final NoteSaver saver;
  // Where removing a property says so, with Undo.
  final Notices? notices;
  // A page that can't change shows its values with nothing to add or remove.
  final bool editable;
  // A property the page menu asked to change (adding it first if missing), by page.
  final ValueNotifier<({String path, String key})?>? asked;
  // The properties the page's parent gives its sub-pages; none at the top level.
  final PropertySchema? schema;
  // The parent's name, as the property panel says it.
  final String folder;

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
  // The typed fields of the parent's own properties, for the keyboard to go to.
  final _typed = <String, FocusNode>{};
  // The whole bar is going, as when its page is left, rather than one row.
  var _leaving = false;

  List<PropertyDefinition> get _defined => widget.schema?.definitions.value ?? const [];

  PropertyDefinition? _definitionOf(String key) =>
      _offered.containsKey(key) ? null : widget.schema?.of(key);

  @override
  void initState() {
    super.initState();
    widget.asked?.addListener(_askedChanged);
    // Asked for before the page showed.
    WidgetsBinding.instance.addPostFrameCallback((_) => _askedChanged());
  }

  @override
  void activate() {
    super.activate();
    _leaving = false;
  }

  @override
  void deactivate() {
    _leaving = true;
    super.deactivate();
  }

  @override
  void dispose() {
    widget.asked?.removeListener(_askedChanged);
    _tagsFocus.dispose();
    for (final focus in _typed.values) {
      focus.dispose();
    }
    super.dispose();
  }

  // Shows the property asked for, then opens its choices, its picker or its field; the new
  // property's key opens the panel that makes one.
  void _askedChanged() {
    final asked = widget.asked;
    final wanted = asked?.value;
    if (!mounted || !widget.editable || wanted == null || wanted.path != widget.saver.path) {
      return;
    }
    asked!.value = null;
    wanted.key == newPropertyKey ? _addOwn() : _show(wanted.key);
  }

  // A new property of the parent's, then its value, at once.
  Future<void> _addOwn() async {
    final schema = widget.schema;
    if (schema == null) return;
    final added = await addProperty(context, owner: schema, folder: widget.folder);
    if (added != null && mounted) _show(added.name);
  }

  // Shows property `key` (adding it first if missing), then opens its choices, picker or field.
  void _show(String key) {
    final defined = _definitionOf(key);
    if (!_offered.containsKey(key) && defined == null) return;
    final properties = widget.saver.properties.value;
    if (properties == null) return;
    final added = !properties.containsKey(key);
    // A box starts unchecked, so the page keeps it.
    if (added && defined?.type == PropertyType.checkbox) {
      _set(key, false);
    } else if (added) {
      setState(() => _adding.add(key));
    }
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      final row = _rows[key]?.currentContext;
      if (!mounted || row == null) return;
      await Scrollable.ensureVisible(row, alignment: 0.3);
      if (!mounted || !row.mounted) return;
      final values = widget.saver.properties.value ?? const {};
      if (defined != null) return _open(row, defined, values[key]);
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

  // Opens the editor of the parent's own property `defined` in its row.
  Future<void> _open(BuildContext row, PropertyDefinition defined, Object? value) async {
    final key = defined.name;
    switch (defined.type) {
      case PropertyType.select || PropertyType.multiSelect:
        await showChoices(
          row,
          choices: defined.choices,
          picked: pickedOf(value),
          many: defined.type == PropertyType.multiSelect,
          onChanged: (value) => _set(key, value),
          onEditChoices: () => _edit(defined),
        );
      case PropertyType.date:
        final picked = await pickDateValue(
          row,
          kind: DateKind.date,
          label: key,
          value: _scalar(value),
        );
        if (picked != null && mounted) _set(key, picked);
      case PropertyType.checkbox:
        break;
      case PropertyType.text || PropertyType.number || PropertyType.url:
        _typed[key]?.requestFocus();
    }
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

  // What was still typed in a field that went: the page's last save takes it. Not in a row
  // removed or changed to another type, which would put the property back.
  void _left(String key, Typed typed) {
    if (!_leaving) return;
    var problem = typed.problem;
    if (problem == null) {
      try {
        return widget.saver.setProperty(key, typed.value);
      } on BridgeError catch (error) {
        problem = error.message;
      }
    }
    final notices = widget.notices;
    // Once the tree, locked as fields go, can redraw.
    scheduleMicrotask(() => notices?.error('Couldn’t change ${propertyLabel(key)}. $problem'));
  }

  // A value that was set comes back with Undo; an empty row being filled in had none to lose.
  void _remove(String key, Map<String, Object?> properties) {
    setState(() {
      _adding.remove(key);
      _problems.remove(key);
    });
    if (!properties.containsKey(key)) return;
    final value = properties[key];
    final saver = widget.saver;
    final notices = widget.notices;
    saver.setProperty(key, null);
    notices?.say(
      'Removed ${propertyLabel(key)}.',
      actionLabel: 'Undo',
      action: () async {
        if (mounted) return _set(key, value);
        // The page was left and its saver closed, so the value goes back to the file.
        try {
          await saver.backend.editProperties(saver.path, [
            PropertyEdit(key: key, valueJson: jsonEncode(value)),
          ]);
        } on Object catch (error) {
          notices.error('Couldn’t put ${propertyLabel(key)} back. ${failureWords(error)}');
        }
      },
    );
  }

  // The menu of the parent's own property, from its name.
  void _menu(BuildContext name, PropertyDefinition defined) {
    final schema = widget.schema;
    if (schema == null) return;
    showPropertyMenu(
      name,
      owner: schema,
      property: defined,
      folder: widget.folder,
      notices: widget.notices,
      fromStart: true,
    );
  }

  // The panel of the parent's own property, from its Edit choices….
  void _edit(PropertyDefinition defined) {
    final schema = widget.schema;
    if (schema == null) return;
    editProperty(context, owner: schema, property: defined, folder: widget.folder);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final schema = widget.schema;
    return ListenableBuilder(
      listenable: Listenable.merge([
        widget.saver.properties,
        ?schema?.definitions,
        ?schema?.failure,
      ]),
      builder: (context, _) {
        final properties = widget.saver.properties.value;
        if (properties == null) {
          return Padding(
            padding: const EdgeInsets.only(bottom: Space.lg),
            child: Text(
              'This page’s details can’t be read, so they can’t be changed here.',
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
          );
        }
        final defined = _defined;
        final (:shown, :missing) = offeredProperties(properties, adding: _adding, defined: defined);
        final failure = schema?.failure.value;
        return Padding(
          padding: const EdgeInsets.only(bottom: Space.lg),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              for (final key in shown)
                _PropertyRow(
                  key: _rows.putIfAbsent(key, GlobalKey.new),
                  label: propertyLabel(key),
                  icon: _iconOf(key, defined),
                  problem: _problems[key],
                  onLabel: widget.editable && _definitionOf(key) != null
                      ? (name) => _menu(name, _definitionOf(key)!)
                      : null,
                  onRemove: widget.editable ? () => _remove(key, properties) : null,
                  child: _field(key, properties, fresh: !properties.containsKey(key)),
                ),
              if (widget.editable && (missing.isNotEmpty || schema != null))
                _AddProperty(
                  missing: missing,
                  defined: defined,
                  canMake: schema != null,
                  onAdd: (key) => key == newPropertyKey ? _addOwn() : _show(key),
                ),
              if (failure != null)
                Semantics(
                  liveRegion: true,
                  child: Text(
                    failure,
                    style: TextStyle(fontSize: Font.small, color: palette.error),
                  ),
                ),
            ],
          ),
        );
      },
    );
  }

  Widget _field(String key, Map<String, Object?> properties, {required bool fresh}) {
    final defined = _definitionOf(key);
    if (defined != null) return _ownField(defined, properties[key], fresh: fresh);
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
        onLeft: (tags) => _left(key, (value: tags, problem: null)),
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

  // A value of the parent's own property, by its type. A value written as another type shows
  // as it is until it is changed here.
  Widget _ownField(PropertyDefinition defined, Object? value, {required bool fresh}) {
    final key = defined.name;
    return switch (defined.type) {
      PropertyType.select || PropertyType.multiSelect => ChoiceField(
        label: key,
        choices: defined.choices,
        picked: pickedOf(value),
        many: defined.type == PropertyType.multiSelect,
        onChanged: (value) => _set(key, value),
        onEditChoices: widget.editable ? () => _edit(defined) : null,
      ),
      PropertyType.date => DateField(
        kind: DateKind.date,
        label: key,
        value: _scalar(value),
        onChanged: (value) => _set(key, value.isEmpty ? null : value),
      ),
      PropertyType.checkbox => Align(
        alignment: Alignment.centerLeft,
        child: AppCheckbox(
          value: value == true,
          label: key,
          onChanged: widget.editable ? (on) => _set(key, on) : null,
        ),
      ),
      PropertyType.text || PropertyType.number || PropertyType.url => TypedField(
        key: ValueKey(('typed', key)),
        label: key,
        value: value is List ? pickedOf(value).join(', ') : _scalar(value),
        type: defined.type,
        autofocus: fresh,
        focusNode: _typed.putIfAbsent(key, () => FocusNode(debugLabel: key)),
        onChanged: (value) => _set(key, value),
        onLeft: (typed) => _left(key, typed),
        onProblem: (problem) {
          if (problem == null && !_problems.containsKey(key)) return;
          setState(() => problem == null ? _problems.remove(key) : _problems[key] = problem);
        },
      ),
    };
  }
}

// A property's icon and name, then its value, then what was refused. The name of one the
// parent gives opens its menu.
class _PropertyRow extends StatelessWidget {
  const _PropertyRow({
    super.key,
    required this.label,
    required this.icon,
    required this.problem,
    required this.onRemove,
    required this.child,
    this.onLabel,
  });

  final String label;
  final IconData icon;
  final String? problem;
  // None where the page can't change.
  final VoidCallback? onRemove;
  // Given the name's own context, for a menu to open from.
  final ValueChanged<BuildContext>? onLabel;
  final Widget child;

  static const _labelWidth = 136.0;
  static const _labelHeight = 32.0;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final name = Row(
      children: [
        Icon(icon, size: 15, color: palette.muted),
        const SizedBox(width: Space.sm),
        Flexible(
          child: Text(
            label,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(fontSize: Font.ui, color: palette.muted),
          ),
        ),
      ],
    );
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
                // At least a field's height at the reader's text size; a larger one wraps the
                // name to a second line.
                child: ConstrainedBox(
                  constraints: BoxConstraints(
                    minHeight: MediaQuery.textScalerOf(context).scale(_labelHeight),
                  ),
                  child: switch (onLabel) {
                    null => name,
                    final onLabel => Builder(
                      builder: (button) => Pressable(
                        onPressed: () => onLabel(button),
                        label: 'Property $label',
                        padding: const EdgeInsets.only(right: Space.xs),
                        child: ExcludeSemantics(
                          child: ConstrainedBox(
                            constraints: BoxConstraints(
                              minHeight: MediaQuery.textScalerOf(context).scale(_labelHeight),
                            ),
                            child: name,
                          ),
                        ),
                      ),
                    ),
                  },
                ),
              ),
              Expanded(child: child),
              if (onRemove != null)
                Pressable(
                  onPressed: onRemove,
                  label: 'Remove $label',
                  padding: const EdgeInsets.all(Space.sm),
                  child: Icon(AppIcons.remove, size: 14, color: palette.faint),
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
  const _AddProperty({
    required this.missing,
    required this.defined,
    required this.canMake,
    required this.onAdd,
  });

  final List<String> missing;
  final List<PropertyDefinition> defined;
  // Whether a new property of the parent's can be made here.
  final bool canMake;
  final ValueChanged<String> onAdd;

  @override
  Widget build(BuildContext context) => AppSelect<String>(
    label: 'Add a property',
    icon: AppIcons.add,
    quiet: true,
    options: [
      for (final key in missing)
        AppSelectOption(key, propertyLabel(key), icon: _iconOf(key, defined)),
      if (canMake) const AppSelectOption(newPropertyKey, 'New property…', icon: AppIcons.add),
    ],
    onChanged: onAdd,
  );
}
