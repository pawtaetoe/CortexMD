// The Table: a row per sub-page, a column per property the view shows. A header sorts by its
// column (again to reverse); one the page defines has a menu to edit or delete it, and "+"
// adds one. A cell edits in place: statuses, agent access and a select's choices from a menu,
// yes/no as a box, a date or time in the picker, a relation's pages from the page picker, the
// rest as text (tags split at commas, a number column numbers only, "Link a page" to make it
// a relation). Enter keeps an edit, Esc drops it.
import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../folder/folder_rows.dart';
import '../../folder/property_types.dart';
import '../../folder/saved_views.dart';
import '../../rust/api/saved_views.dart';
import '../../state/folder_state.dart';
import '../../state/page_paths.dart';
import '../../state/page_views.dart';
import '../kit/app_icons.dart';
import '../kit/app_scroll.dart';
import '../kit/cut_text.dart';
import '../kit/list_motion.dart';
import '../page/property_editor.dart';
import '../page/property_fields.dart'
    show DateKind, StatusChip, dateWords, pickDateValue, showChoices;
import '../kit/popup.dart';
import '../kit/app_checkbox.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import '../layout.dart';
import 'property_value.dart';
import 'relation_picker.dart';

// The Name column's least width at the normal text size; it takes what the others leave.
const _leastTitle = 260.0;
const _cellWidth = 160.0;
const _addWidth = 40.0;
const _rowHeight = 36.0;

// A line's height for a table row or list line: `height` at the normal text size, grown with
// the reader's, and never under a touch target.
double lineHeight(BuildContext context, double height) =>
    math.max(MediaQuery.textScalerOf(context).scale(height), minHit(context));

class FolderTable extends StatefulWidget {
  const FolderTable({super.key, required this.folder, required this.links});

  final FolderState folder;
  final FolderLinks links;

  @override
  State<FolderTable> createState() => _FolderTableState();
}

class _FolderTableState extends State<FolderTable> {
  // A re-sorted row slides from where it showed; one a search brings back fades in.
  late final _motion = ListMotion(extentOf: (_) => _extent);
  var _extent = _rowHeight;
  final _columns = ScrollController();
  // The whole table is going, as when its page is left, rather than one row or column.
  var _leaving = false;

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
    _columns.dispose();
    super.dispose();
  }

  // What was still typed in a cell that went is kept, once the tree, locked as cells go, can
  // redraw. Not in a row or column taken out. Another layout takes columns out before the table
  // has faded.
  void _cellLeft(FolderRow row, String column, Typed typed) {
    if (!_leaving && folder.layout == PageMode.table) return;
    scheduleMicrotask(() => folder.editTyped(row, column, typed));
  }

  FolderState get folder => widget.folder;
  FolderLinks get links => widget.links;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([
        folder.rows,
        folder.view,
        folder.properties,
        folder.definitions,
      ]),
      builder: (context, _) {
        final rows = folder.rows.value;
        _extent = lineHeight(context, _rowHeight);
        _motion.update({
          '': [for (final row in rows) row.path],
        });
        final view = folder.view.value;
        final columns = shownKeys(view, folder.properties.value);
        final adds = links.editable;
        final least =
            MediaQuery.textScalerOf(context).scale(_leastTitle) +
            columns.length * _cellWidth +
            (adds ? _addWidthOf(context) : 0);
        final table = Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _Header(
              columns: columns,
              sort: view.sorts.firstOrNull,
              folder: folder,
              links: links,
              onSort: (column) => folder.change(view.copyWith(sorts: [_pressed(view, column)])),
            ),
            Divider(height: 1, thickness: 1, color: palette.border),
            Expanded(
              child: rows.isEmpty
                  ? const NoMatches()
                  : ListView.builder(
                      itemExtent: _extent,
                      itemCount: rows.length,
                      itemBuilder: (context, index) => MotionItem(
                        key: ValueKey(rows[index].path),
                        motion: _motion,
                        list: '',
                        id: rows[index].path,
                        child: _Row(
                          row: rows[index],
                          columns: columns,
                          folder: folder,
                          links: links,
                          onLeft: _cellLeft,
                        ),
                      ),
                    ),
            ),
          ],
        );
        return AppScrollbar(
          controller: _columns,
          child: LayoutBuilder(
            builder: (context, room) => SingleChildScrollView(
              controller: _columns,
              scrollDirection: Axis.horizontal,
              child: SizedBox(width: math.max(least, room.maxWidth), child: table),
            ),
          ),
        );
      },
    );
  }
}

// The header's "+", a touch target wide on touch.
double _addWidthOf(BuildContext context) => math.max(_addWidth, minHit(context));

// A header pressed: ascending first, then descending.
FolderViewSort _pressed(SavedFolderView view, String column) {
  final sort = view.sorts.firstOrNull;
  final again = sort != null && sort.property == column && !sort.descending;
  return FolderViewSort(property: column, descending: again);
}

// What a view says when its filters keep none of the sub-pages.
class NoMatches extends StatelessWidget {
  const NoMatches({super.key});

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(Space.md),
    child: Text(
      'No sub-pages match. Change the filter or the search to see more.',
      style: TextStyle(fontSize: Font.ui, color: Palette.of(context).muted),
    ),
  );
}

// The column names, each sorting by its column; a column the page defines has a menu to sort,
// edit or delete it, and "+" at the end adds a property where pages can be written.
class _Header extends StatelessWidget {
  const _Header({
    required this.columns,
    required this.sort,
    required this.onSort,
    required this.folder,
    required this.links,
  });

  final List<String> columns;
  final FolderViewSort? sort;
  final ValueChanged<String> onSort;
  final FolderState folder;
  final FolderLinks links;

  void _menu(BuildContext anchor, PropertyDefinition property) {
    final view = folder.view.value;
    void sortBy(bool descending) => folder.change(
      view.copyWith(
        sorts: [FolderViewSort(property: property.name, descending: descending)],
      ),
    );
    showPropertyMenu(
      anchor,
      owner: folder,
      property: property,
      folder: fileNameOf(folder.path),
      notices: links.notices,
      before: [
        MenuEntry('Sort ascending', () => sortBy(false), icon: AppIcons.sortAscending),
        MenuEntry('Sort descending', () => sortBy(true), icon: AppIcons.sortDescending),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final writes = links.editable;
    Widget heading(String key, String label, [double? width]) {
      final sorted = sort?.property == key;
      final down = sort?.descending ?? false;
      final defined = key == 'title' ? null : folder.schema.of(key);
      return SizedBox(
        width: width,
        child: Row(
          children: [
            Expanded(
              child: Pressable(
                onPressed: () => onSort(key),
                label: sorted
                    ? '$label, sorted ${down ? 'descending' : 'ascending'}'
                    : 'Sort by $label',
                padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.sm),
                child: ExcludeSemantics(
                  child: Row(
                    children: [
                      if (defined != null) ...[
                        Icon(propertyTypeIcon(defined.type), size: 13, color: palette.faint),
                        const SizedBox(width: Space.xs),
                      ],
                      Flexible(
                        child: Text(
                          label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: Font.small,
                            fontWeight: FontWeight.w600,
                            color: sorted ? palette.text : palette.muted,
                          ),
                        ),
                      ),
                      if (sorted)
                        Icon(
                          down ? AppIcons.sortDescending : AppIcons.sortAscending,
                          size: 13,
                          color: palette.muted,
                        ),
                    ],
                  ),
                ),
              ),
            ),
            if (defined != null && writes)
              Builder(
                builder: (anchor) => Pressable(
                  onPressed: () => _menu(anchor, defined),
                  label: 'More for the property $label',
                  padding: const EdgeInsets.symmetric(horizontal: Space.xxs, vertical: Space.sm),
                  child: Icon(AppIcons.more, size: 14, color: palette.faint),
                ),
              ),
          ],
        ),
      );
    }

    return Row(
      children: [
        Expanded(child: heading('title', 'Name')),
        for (final key in columns) heading(key, columnLabel(key), _cellWidth),
        if (writes)
          SizedBox(
            width: _addWidthOf(context),
            child: Pressable(
              onPressed: () async {
                final added = await addProperty(
                  context,
                  owner: folder,
                  folder: fileNameOf(folder.path),
                );
                // A view that names its columns shows the new one too.
                final view = folder.view.value;
                final shown = view.shown;
                if (added == null || shown == null || shown.contains(added.name)) return;
                folder.change(view.copyWith(shown: () => [...shown, added.name]));
              },
              label: 'Add a property',
              padding: const EdgeInsets.all(Space.sm),
              child: Icon(AppIcons.add, size: 15, color: palette.muted),
            ),
          ),
      ],
    );
  }
}

class _Row extends StatelessWidget {
  const _Row({
    required this.row,
    required this.columns,
    required this.folder,
    required this.links,
    required this.onLeft,
  });

  final FolderRow row;
  final List<String> columns;
  final FolderState folder;
  final FolderLinks links;
  final CellLeft onLeft;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return DecoratedBox(
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: palette.border.withAlpha(140))),
      ),
      child: Row(
        children: [
          Expanded(
            child: Pressable(
              onPressed: () => links.openRow(row),
              label: 'Open ${row.title}',
              child: Row(
                children: [
                  Text(row.icon ?? '', style: const TextStyle(fontSize: Font.ui)),
                  if (row.icon != null) const SizedBox(width: Space.tight),
                  Expanded(
                    child: CutText(
                      row.title.isEmpty ? 'Untitled' : row.title,
                      style: TextStyle(
                        fontSize: Font.ui,
                        fontWeight: FontWeight.w500,
                        color: palette.text,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
          for (final key in columns)
            SizedBox(
              width: _cellWidth,
              child: FolderCell(
                row: row,
                column: key,
                folder: folder,
                links: links,
                onLeft: onLeft,
              ),
            ),
          // Under the header's "+", so the columns line up.
          if (links.editable) SizedBox(width: _addWidthOf(context)),
        ],
      ),
    );
  }
}

typedef CellLeft = void Function(FolderRow row, String column, Typed typed);

// One property of a row, edited in place.
class FolderCell extends StatefulWidget {
  const FolderCell({
    super.key,
    required this.row,
    required this.column,
    required this.folder,
    required this.links,
    required this.onLeft,
  });

  final FolderRow row;
  final String column;
  final FolderState folder;
  final FolderLinks links;
  // Told what was typed and not kept yet as the cell goes; the tree is locked then.
  final CellLeft onLeft;

  @override
  State<FolderCell> createState() => _FolderCellState();
}

class _FolderCellState extends State<FolderCell> {
  TextEditingController? _editing;

  Object? get _value => widget.row.properties[widget.column];

  PropertyDefinition? get _defined => widget.folder.schema.of(widget.column);

  CellKind get _kind => kindOf(widget.row, widget.column, _defined);

  // The text the edit under way began with.
  var _before = '';

  @override
  void dispose() {
    if (_typed() case final typed?) widget.onLeft(widget.row, widget.column, typed);
    _editing?.dispose();
    super.dispose();
  }

  void _start() {
    final text = _kind == CellKind.tags
        ? tagsOf(widget.row.properties).join(', ')
        : cellText(_value);
    _before = text;
    setState(() {
      _editing = TextEditingController(text: text)
        ..selection = TextSelection(baseOffset: 0, extentOffset: text.length);
    });
  }

  void _stop() {
    _editing?.dispose();
    setState(() => _editing = null);
  }

  // Keeps the text typed; a cell whose text can't be goes back and says why.
  void _keep() {
    final typed = _typed();
    _stop();
    if (typed != null) widget.folder.editTyped(widget.row, widget.column, typed);
  }

  // The text typed as the column's kind of value; null when nothing changed.
  Typed? _typed() {
    final text = _editing?.text.trim();
    if (text == null || text == _before.trim()) return null;
    if (_kind == CellKind.tags) {
      final tags = [
        for (final tag in text.split(','))
          if (tag.trim().isNotEmpty) tag.trim(),
      ];
      return (value: tags.isEmpty ? null : tags, problem: null);
    }
    final typed = _kind == CellKind.number
        ? typedNumber(text)
        : (value: typedValue(text, _value), problem: null);
    return typed.problem == null && typed.value == _value ? null : typed;
  }

  // Leaving the cell keeps the edit, as in the property bar; not for another window.
  void _focusMoved(bool inside) {
    final app = WidgetsBinding.instance.lifecycleState ?? AppLifecycleState.resumed;
    if (!inside && _editing != null && app == AppLifecycleState.resumed) _keep();
  }

  // A date or time is picked, never typed; Clear empties it.
  Future<void> _pick() async {
    final kind = _kind == CellKind.date ? DateKind.date : DateKind.time;
    final text = cellText(_value);
    final picked = await pickDateValue(
      context,
      kind: kind,
      label: columnLabel(widget.column),
      value: text,
      onCleared: text.isEmpty ? null : () => widget.folder.edit(widget.row, widget.column, null),
    );
    if (picked != null && picked != text) widget.folder.edit(widget.row, widget.column, picked);
  }

  // Makes the cell a relation to a page chosen in the picker.
  Future<void> _link() async {
    _stop();
    await widget.links.linkPage(widget.row, widget.column);
  }

  void _choose(List<(String, String)> options, String noneLabel) => showMenuFrom(context, [
    for (final (value, label) in options)
      MenuEntry(
        label,
        () => widget.folder.edit(widget.row, widget.column, value),
        checked: value == _value,
      ),
    null,
    MenuEntry(noneLabel, () => widget.folder.edit(widget.row, widget.column, null)),
  ]);

  // A select's or multi-select's choices, as the property bar lists them.
  void _choices() {
    final defined = _defined!;
    showChoices(
      context,
      choices: defined.choices,
      picked: pickedOf(_value),
      many: _kind == CellKind.multi,
      onChanged: (value) => widget.folder.edit(widget.row, widget.column, value),
    );
  }

  void _relationMenu() {
    final pages = widget.row.relations[widget.column] ?? const <RelatedPage>[];
    showMenuFrom(context, [
      MenuEntry('Link a page…', () => widget.links.linkPage(widget.row, widget.column)),
      null,
      for (final (at, page) in pages.indexed)
        MenuEntry(
          'Remove ${page.title}',
          () => unlink(widget.folder, widget.row, widget.column, at),
        ),
    ]);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final label = columnLabel(widget.column);
    final editing = _editing;
    if (editing != null) {
      final line = BorderSide(color: palette.focus);
      return CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): _stop},
        // Hears the focus leave the field and its button both.
        child: Focus(
          canRequestFocus: false,
          skipTraversal: true,
          onFocusChange: _focusMoved,
          child: TextField(
            controller: editing,
            autofocus: true,
            onSubmitted: (_) => _keep(),
            onTapOutside: (_) => _keep(),
            style: TextStyle(fontSize: Font.ui, color: palette.text),
            decoration: InputDecoration(
              isDense: true,
              hintText: label,
              contentPadding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.sm),
              suffixIcon: _kind == CellKind.text
                  ? Tooltip(
                      message: 'Link a page',
                      child: TapRegion(
                        // Pressing it leaves the edit to the picker, not to a tap outside.
                        groupId: EditableText,
                        child: Pressable(
                          onPressed: _link,
                          label: 'Link a page',
                          padding: const EdgeInsets.all(Space.xs),
                          child: Icon(AppIcons.linkPage, size: 15, color: palette.muted),
                        ),
                      ),
                    )
                  : null,
              suffixIconConstraints: const BoxConstraints(minWidth: 24, minHeight: 24),
              border: OutlineInputBorder(borderSide: line),
              focusedBorder: OutlineInputBorder(borderSide: line),
            ),
          ),
        ),
      );
    }
    final kind = _kind;
    if (kind == CellKind.check) {
      return Align(
        alignment: Alignment.centerLeft,
        child: AppCheckbox(
          value: _value == true,
          label: '$label of ${widget.row.title}',
          onChanged: (on) => widget.folder.edit(widget.row, widget.column, on),
        ),
      );
    }
    if (kind == CellKind.relation) {
      final pages = widget.row.relations[widget.column]!;
      return Row(
        children: [
          Expanded(
            child: ClipRect(
              child: OverflowBox(
                alignment: Alignment.centerLeft,
                maxWidth: double.infinity,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    for (final page in pages)
                      Padding(
                        padding: const EdgeInsets.only(right: Space.xs),
                        child: PageChip(page: page, onOpen: widget.links.openPage),
                      ),
                  ],
                ),
              ),
            ),
          ),
          Pressable(
            onPressed: _relationMenu,
            label: 'Change $label of ${widget.row.title}',
            padding: const EdgeInsets.all(Space.xs),
            child: Icon(AppIcons.dropdown, size: 15, color: palette.faint),
          ),
        ],
      );
    }
    final picked = pickedOf(_value);
    final shown = switch (kind) {
      CellKind.status => _value == null ? '' : statusLabel(cellText(_value)),
      CellKind.access => _value == null ? '' : accessLabel(cellText(_value)),
      CellKind.tags => tagsOf(widget.row.properties).join(', '),
      CellKind.date => dateWords(context, DateKind.date, cellText(_value)),
      CellKind.time => dateWords(context, DateKind.time, cellText(_value)),
      CellKind.select || CellKind.multi => picked.join(', '),
      _ => cellText(_value),
    };
    final VoidCallback onPressed = switch (kind) {
      CellKind.status => () => _choose(statuses, 'No status'),
      CellKind.access => () => _choose(accessLevels, 'Clear'),
      CellKind.select || CellKind.multi => _choices,
      // Lists and maps beyond tags and relations are kept as written; edit them on the page.
      CellKind.list => () {},
      CellKind.date || CellKind.time => _pick,
      _ => _start,
    };
    final chips = switch (kind) {
      CellKind.status when shown.isNotEmpty => [shown],
      CellKind.select || CellKind.multi => picked,
      _ => const <String>[],
    };
    return Pressable(
      onPressed: kind == CellKind.list ? null : onPressed,
      label: '$label of ${widget.row.title}: ${shown.isEmpty ? 'empty' : shown}. Edit',
      radius: 0,
      child: ExcludeSemantics(
        child: chips.isNotEmpty
            ? ClipRect(
                child: OverflowBox(
                  alignment: Alignment.centerLeft,
                  maxWidth: double.infinity,
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      for (final chip in chips)
                        Padding(
                          padding: const EdgeInsets.only(right: Space.xs),
                          child: kind == CellKind.status
                              ? StatusChip(status: cellText(_value), label: chip)
                              : ValueChip(chip),
                        ),
                    ],
                  ),
                ),
              )
            : Text(
                shown,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                textAlign: kind == CellKind.number ? TextAlign.end : TextAlign.start,
                style: TextStyle(
                  fontSize: Font.ui,
                  color: palette.text,
                  fontFeatures: kind == CellKind.number
                      ? const [FontFeature.tabularFigures()]
                      : null,
                ),
              ),
      ),
    );
  }
}

// A choice or tag as a soft chip; `spoken` leads what screen readers say for it.
class ValueChip extends StatelessWidget {
  const ValueChip(this.label, {super.key, this.spoken = ''});

  final String label;
  final String spoken;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: '$spoken$label',
      excludeSemantics: true,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 1),
        decoration: BoxDecoration(
          color: palette.codeFill,
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: palette.border),
        ),
        child: Text(
          label,
          style: TextStyle(fontSize: Font.small, color: palette.text),
        ),
      ),
    );
  }
}
