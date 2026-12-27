// The open view's Filter, Sort and Show properties panels. A change shows at once behind the
// panel and, on a saved view, is written to its file. A filter still being written (no value
// yet) keeps no sub-page out.
import 'package:flutter/material.dart';

import '../../folder/folder_rows.dart';
import '../../folder/property_types.dart';
import '../../folder/saved_views.dart';
import '../../rust/api/saved_views.dart';
import '../../state/folder_state.dart';
import '../kit/app_checkbox.dart';
import '../kit/buttons.dart';
import '../page/property_fields.dart' show DateKind, PickerField, textAtEnd;
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';

const _title = 'title';

String _propertyLabel(String key) => key == _title ? 'Name' : columnLabel(key);

// Name first, then every property the sub-pages have.
List<String> _choosable(FolderState folder) => [_title, ...folder.properties.value];

Future<void> showFilterEditor(BuildContext context, FolderState folder) =>
    showPanel<void>(context, (context) => _FilterEditor(folder: folder));

Future<void> showSortEditor(BuildContext context, FolderState folder) =>
    showPanel<void>(context, (context) => _SortEditor(folder: folder));

Future<void> showPropertiesEditor(BuildContext context, FolderState folder) =>
    showPanel<void>(context, (context) => _PropertiesEditor(folder: folder));

// A panel over the open view that redraws as it changes.
class _Panel extends StatelessWidget {
  const _Panel({required this.folder, required this.heading, required this.body});

  final FolderState folder;
  final String heading;
  final List<Widget> Function(BuildContext context, SavedFolderView view) body;

  @override
  Widget build(BuildContext context) => PanelCard(
    label: heading,
    width: 520,
    child: Padding(
      padding: const EdgeInsets.all(Space.lg),
      child: ValueListenableBuilder<SavedFolderView>(
        valueListenable: folder.view,
        builder: (context, view, _) => Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading(heading, onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.sm),
            ...body(context, view),
          ],
        ),
      ),
    ),
  );
}

// Above and below a choice's words.
const _choicePadding = 7.0;

// A quiet button naming the choice made, opening a menu of the others: as wide as its words,
// which shorten only when a whole line is too narrow for them.
class _Choice<T> extends StatelessWidget {
  const _Choice({
    required this.spoken,
    required this.chosen,
    required this.values,
    required this.nameOf,
    required this.onChosen,
  });

  final String spoken;
  final T chosen;
  final List<T> values;
  final String Function(T value) nameOf;
  final ValueChanged<T> onChosen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: () => showMenuFrom(context, [
        for (final value in values)
          MenuEntry(nameOf(value), () => onChosen(value), checked: value == chosen),
      ]),
      label: '$spoken: ${nameOf(chosen)}. Change',
      fill: palette.raised,
      padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: _choicePadding),
      child: ExcludeSemantics(
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Flexible(
              child: Text(
                nameOf(chosen),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
            ),
            const SizedBox(width: Space.xs),
            Icon(Icons.expand_more, size: 15, color: palette.muted),
          ],
        ),
      ),
    );
  }
}

// One filter or sort: its parts, wrapping where they don't fit side by side, and the button
// that removes it beside their first line.
class _Entry extends StatelessWidget {
  const _Entry({required this.parts, required this.removes, required this.onRemove});

  final List<Widget> parts;
  // What the button says to screen readers.
  final String removes;
  final VoidCallback onRemove;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: Space.sm),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Expanded(
          child: Wrap(
            spacing: Space.sm,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: parts,
          ),
        ),
        const SizedBox(width: Space.sm),
        Pressable(
          onPressed: onRemove,
          label: removes,
          padding: const EdgeInsets.symmetric(horizontal: Space.tight, vertical: _choicePadding),
          child: Stack(
            alignment: Alignment.center,
            children: [
              // As tall as a choice's words, so the two line up at any text size.
              const Text('', style: TextStyle(fontSize: Font.ui)),
              Icon(Icons.close, size: 15, color: Palette.of(context).muted),
            ],
          ),
        ),
      ],
    ),
  );
}

Widget _none(BuildContext context, String text) => Padding(
  padding: const EdgeInsets.symmetric(vertical: Space.sm),
  child: Text(
    text,
    style: TextStyle(fontSize: Font.ui, color: Palette.of(context).muted),
  ),
);

class _FilterEditor extends StatelessWidget {
  const _FilterEditor({required this.folder});

  final FolderState folder;

  void _set(SavedFolderView view, int at, FolderViewFilter filter) =>
      folder.change(view.copyWith(filters: [...view.filters]..[at] = filter));

  List<String> _conditions(String property) => conditionsFor(property, folder.schema.of(property));

  // Another property starts with no value, and keeps the condition only if it has it.
  void _setProperty(SavedFolderView view, int at, String property) {
    final filter = view.filters[at];
    if (property == filter.property) return;
    final offered = _conditions(property);
    _set(
      view,
      at,
      FolderViewFilter(
        property: property,
        condition: offered.contains(filter.condition) ? filter.condition : offered.first,
      ),
    );
  }

  @override
  Widget build(BuildContext context) => _Panel(
    folder: folder,
    heading: 'Filter',
    body: (context, view) => [
      if (view.filters.isEmpty) _none(context, 'Every sub-page shows. Add a filter to show fewer.'),
      for (final (at, filter) in view.filters.indexed)
        _Entry(
          removes: 'Remove the filter on ${_propertyLabel(filter.property)}',
          onRemove: () => folder.change(view.copyWith(filters: [...view.filters]..removeAt(at))),
          parts: [
            _Choice<String>(
              spoken: 'Property',
              chosen: filter.property,
              values: _choosable(folder),
              nameOf: _propertyLabel,
              onChosen: (property) => _setProperty(view, at, property),
            ),
            _Choice<String>(
              spoken: 'Condition',
              chosen: filter.condition,
              values: _conditions(filter.property),
              nameOf: conditionLabel,
              onChosen: (condition) => _set(
                view,
                at,
                FolderViewFilter(
                  property: filter.property,
                  condition: condition,
                  value: takesOf(condition) == Takes.nothing ? null : filter.value,
                ),
              ),
            ),
            if (takesOf(filter.condition) != Takes.nothing)
              _FilterValue(
                at: at,
                filter: filter,
                choices: _choicesOf(filter.property, folder.schema.of(filter.property)),
                onChanged: (value) => _set(
                  view,
                  at,
                  FolderViewFilter(
                    property: filter.property,
                    condition: filter.condition,
                    value: value,
                  ),
                ),
              ),
          ],
        ),
      const SizedBox(height: Space.xs),
      Align(
        alignment: Alignment.centerLeft,
        child: LabelButton(
          'Add a filter',
          onPressed: () => folder.change(
            view.copyWith(
              filters: [
                ...view.filters,
                FolderViewFilter(
                  property: folder.properties.value.contains('status') ? 'status' : _title,
                  condition: 'is',
                ),
              ],
            ),
          ),
        ),
      ),
    ],
  );
}

// The values a property is chosen from, as (stored, shown), or null when it is typed: a
// select's or multi-select's own choices.
List<(String, String)>? _choicesOf(String property, PropertyDefinition? defined) =>
    switch (property) {
      'status' => statuses,
      'write_policy' => accessLevels,
      _ when defined?.type.hasChoices ?? false => [
        for (final choice in defined!.choices) (choice, choice),
      ],
      _ => null,
    };

// The width of a value typed or picked as a day, in ems of the text: room for a whole date and
// a few words. Beside the condition where that fits, else on a line of its own.
const _valueEms = 14.0;

// What a filter compares with: a day from the picker, a status, agent access or a choice from
// a menu, else text typed.
class _FilterValue extends StatelessWidget {
  const _FilterValue({
    required this.at,
    required this.filter,
    required this.choices,
    required this.onChanged,
  });

  final int at;
  final FolderViewFilter filter;
  final List<(String, String)>? choices;
  final ValueChanged<String> onChanged;

  @override
  Widget build(BuildContext context) {
    final value = filter.value ?? '';
    final choices = this.choices;
    if (choices != null &&
        takesOf(filter.condition) == Takes.text &&
        filter.condition != 'contains') {
      return _Choice<String>(
        spoken: 'Value',
        chosen: value,
        values: [for (final (stored, _) in choices) stored],
        nameOf: (stored) => stored.isEmpty
            ? 'Choose a value'
            : choices.where((each) => each.$1 == stored).firstOrNull?.$2 ?? stored,
        onChosen: onChanged,
      );
    }
    return ConstrainedBox(
      constraints: BoxConstraints(
        maxWidth: MediaQuery.textScalerOf(context).scale(Font.ui) * _valueEms,
      ),
      child: takesOf(filter.condition) == Takes.day
          ? PickerField(
              kind: DateKind.date,
              label: 'Date',
              value: value,
              empty: 'Pick a date',
              onChanged: onChanged,
            )
          : _FilterText(
              key: ValueKey((at, filter.property, filter.condition)),
              filter: filter,
              onChanged: onChanged,
            ),
    );
  }
}

class _FilterText extends StatefulWidget {
  const _FilterText({super.key, required this.filter, required this.onChanged});

  final FolderViewFilter filter;
  final ValueChanged<String> onChanged;

  @override
  State<_FilterText> createState() => _FilterTextState();
}

class _FilterTextState extends State<_FilterText> {
  late final _text = TextEditingController(text: _value);

  String get _value => widget.filter.value ?? '';

  // Another filter takes this place when one above it is removed. Typing changes the view at
  // once, so the two differ only then.
  @override
  void didUpdateWidget(_FilterText old) {
    super.didUpdateWidget(old);
    if (_value != _text.text) _text.value = textAtEnd(_value);
  }

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return TextField(
      controller: _text,
      onChanged: widget.onChanged,
      style: TextStyle(fontSize: Font.ui, color: palette.text),
      decoration: InputDecoration(
        isDense: true,
        hintText: 'Value',
        hintStyle: TextStyle(color: palette.faint),
        contentPadding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.sm),
      ),
    );
  }
}

class _SortEditor extends StatelessWidget {
  const _SortEditor({required this.folder});

  final FolderState folder;

  void _set(SavedFolderView view, int at, FolderViewSort sort) =>
      folder.change(view.copyWith(sorts: [...view.sorts]..[at] = sort));

  @override
  Widget build(BuildContext context) => _Panel(
    folder: folder,
    heading: 'Sort',
    body: (context, view) => [
      if (view.sorts.isEmpty) _none(context, 'Sub-pages show by name. Add a sort to order them.'),
      for (final (at, sort) in view.sorts.indexed)
        _Entry(
          removes: 'Remove the sort by ${_propertyLabel(sort.property)}',
          onRemove: () => folder.change(view.copyWith(sorts: [...view.sorts]..removeAt(at))),
          parts: [
            Text(
              at == 0 ? 'By' : 'Then by',
              style: TextStyle(fontSize: Font.ui, color: Palette.of(context).muted),
            ),
            _Choice<String>(
              spoken: 'Sort by',
              chosen: sort.property,
              values: _choosable(folder),
              nameOf: _propertyLabel,
              onChosen: (property) =>
                  _set(view, at, FolderViewSort(property: property, descending: sort.descending)),
            ),
            _Choice<bool>(
              spoken: 'Order',
              chosen: sort.descending,
              values: const [false, true],
              nameOf: (descending) => descending ? 'Descending' : 'Ascending',
              onChosen: (descending) =>
                  _set(view, at, FolderViewSort(property: sort.property, descending: descending)),
            ),
          ],
        ),
      const SizedBox(height: Space.xs),
      Align(
        alignment: Alignment.centerLeft,
        child: LabelButton(
          'Add a sort',
          onPressed: () {
            final used = {for (final sort in view.sorts) sort.property};
            final next = _choosable(folder).where((key) => !used.contains(key)).firstOrNull;
            if (next == null) return;
            folder.change(
              view.copyWith(
                sorts: [
                  ...view.sorts,
                  FolderViewSort(property: next, descending: false),
                ],
              ),
            );
          },
        ),
      ),
    ],
  );
}

class _PropertiesEditor extends StatelessWidget {
  const _PropertiesEditor({required this.folder});

  final FolderState folder;

  @override
  Widget build(BuildContext context) => _Panel(
    folder: folder,
    heading: 'Show properties',
    body: (context, view) {
      final known = folder.properties.value;
      final shown = shownKeys(view, known);
      return [
        if (known.isEmpty) _none(context, 'The sub-pages have no properties yet.'),
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 360),
          child: ListView(
            shrinkWrap: true,
            children: [
              for (final key in known)
                AppCheckboxRow(
                  value: shown.contains(key),
                  label: columnLabel(key),
                  onChanged: (on) => folder.change(
                    view.copyWith(
                      shown: () => [
                        for (final each in known)
                          if (each == key ? on : shown.contains(each)) each,
                      ],
                    ),
                  ),
                ),
            ],
          ),
        ),
        if (view.shown != null) ...[
          const SizedBox(height: Space.sm),
          Align(
            alignment: Alignment.centerLeft,
            child: LabelButton(
              'Show the layout’s own',
              onPressed: () => folder.change(view.copyWith(shown: () => null)),
            ),
          ),
        ],
      ];
    },
  );
}
