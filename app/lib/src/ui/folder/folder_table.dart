// The Table: a row per sub-page, a column per property the view shows. A header sorts by its
// column (again to reverse); a cell edits in place: statuses and agent access from a menu,
// yes/no as a box, a relation's pages from the page picker, the rest as text (tags split at
// commas, "Link a page" to make it a relation). Enter keeps an edit, Esc drops it.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../calendar/calendar_dates.dart';
import '../../folder/folder_rows.dart';
import '../../folder/saved_views.dart';
import '../../rust/api/saved_views.dart';
import '../../state/folder_state.dart';
import '../kit/app_scroll.dart';
import '../kit/list_motion.dart';
import '../page/property_fields.dart' show DateKind, dateWords;
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'property_value.dart';
import 'relation_picker.dart';

const _titleWidth = 260.0;
const _cellWidth = 160.0;
const _rowHeight = 36.0;
const _errorWidth = 240.0;

class FolderTable extends StatefulWidget {
  const FolderTable({super.key, required this.folder, required this.links});

  final FolderState folder;
  final FolderLinks links;

  @override
  State<FolderTable> createState() => _FolderTableState();
}

class _FolderTableState extends State<FolderTable> {
  // A re-sorted row slides from where it showed; one a search brings back fades in.
  final _motion = ListMotion(extentOf: (_) => _rowHeight);
  final _columns = ScrollController();

  @override
  void dispose() {
    _columns.dispose();
    super.dispose();
  }

  FolderState get folder => widget.folder;
  FolderLinks get links => widget.links;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([folder.rows, folder.view, folder.properties]),
      builder: (context, _) {
        final rows = folder.rows.value;
        _motion.update({
          '': [for (final row in rows) row.path],
        });
        final view = folder.view.value;
        final columns = shownKeys(view, folder.properties.value);
        final width = _titleWidth + columns.length * _cellWidth;
        return AppScrollbar(
          controller: _columns,
          child: SingleChildScrollView(
            controller: _columns,
            scrollDirection: Axis.horizontal,
            child: SizedBox(
              width: width,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  _Header(
                    columns: columns,
                    sort: view.sorts.firstOrNull,
                    onSort: (column) =>
                        folder.change(view.copyWith(sorts: [_pressed(view, column)])),
                  ),
                  Divider(height: 1, thickness: 1, color: palette.border),
                  Expanded(
                    child: rows.isEmpty
                        ? const NoMatches()
                        : ListView.builder(
                            itemExtent: _rowHeight,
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
                              ),
                            ),
                          ),
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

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

class _Header extends StatelessWidget {
  const _Header({required this.columns, required this.sort, required this.onSort});

  final List<String> columns;
  final FolderViewSort? sort;
  final ValueChanged<String> onSort;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    Widget heading(String key, String label, double width) {
      final sorted = sort?.property == key;
      final down = sort?.descending ?? false;
      return SizedBox(
        width: width,
        child: Pressable(
          onPressed: () => onSort(key),
          label: sorted ? '$label, sorted ${down ? 'descending' : 'ascending'}' : 'Sort by $label',
          padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.sm),
          child: ExcludeSemantics(
            child: Row(
              children: [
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
                    down ? Icons.arrow_downward : Icons.arrow_upward,
                    size: 13,
                    color: palette.muted,
                  ),
              ],
            ),
          ),
        ),
      );
    }

    return Row(
      children: [
        heading('title', 'Name', _titleWidth),
        for (final key in columns) heading(key, columnLabel(key), _cellWidth),
      ],
    );
  }
}

class _Row extends StatelessWidget {
  const _Row({required this.row, required this.columns, required this.folder, required this.links});

  final FolderRow row;
  final List<String> columns;
  final FolderState folder;
  final FolderLinks links;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return DecoratedBox(
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: palette.border.withAlpha(140))),
      ),
      child: Row(
        children: [
          SizedBox(
            width: _titleWidth,
            child: Pressable(
              onPressed: () => links.openRow(row),
              label: 'Open ${row.title}',
              child: Row(
                children: [
                  Text(row.icon ?? '', style: const TextStyle(fontSize: Font.ui)),
                  if (row.icon != null) const SizedBox(width: Space.tight),
                  Expanded(
                    child: Text(
                      row.title.isEmpty ? 'Untitled' : row.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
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
              child: FolderCell(row: row, column: key, folder: folder, links: links),
            ),
        ],
      ),
    );
  }
}

// One property of a row, edited in place.
class FolderCell extends StatefulWidget {
  const FolderCell({
    super.key,
    required this.row,
    required this.column,
    required this.folder,
    required this.links,
  });

  final FolderRow row;
  final String column;
  final FolderState folder;
  final FolderLinks links;

  @override
  State<FolderCell> createState() => _FolderCellState();
}

class _FolderCellState extends State<FolderCell> {
  TextEditingController? _editing;
  String? _invalid;
  // The error shows in an overlay under the editor, so the row keeps its height and the table
  // its FLIP extents.
  final _anchor = LayerLink();
  final _errorPortal = OverlayPortalController();

  Object? get _value => widget.row.properties[widget.column];

  CellKind get _kind => kindOf(widget.row, widget.column);

  @override
  void dispose() {
    _editing?.dispose();
    super.dispose();
  }

  void _start() {
    final text = _kind == CellKind.tags
        ? tagsOf(widget.row.properties).join(', ')
        : cellText(_value);
    setState(() {
      _invalid = null;
      _editing = TextEditingController(text: text)
        ..selection = TextSelection(baseOffset: 0, extentOffset: text.length);
    });
  }

  void _stop() {
    _editing?.dispose();
    setState(() => _editing = null);
  }

  void _refuse(String problem) {
    setState(() => _invalid = problem);
    if (!_errorPortal.isShowing) _errorPortal.show();
  }

  // Keeps the text typed as the column's kind of value, or says why it can't.
  void _keep() {
    final text = _editing!.text.trim();
    final Object? value;
    switch (_kind) {
      case CellKind.tags:
        final tags = [
          for (final tag in text.split(','))
            if (tag.trim().isNotEmpty) tag.trim(),
        ];
        value = tags.isEmpty ? null : tags;
      case CellKind.date when text.isNotEmpty && !isDay(text):
        _refuse('Write a date as YYYY-MM-DD.');
        return;
      case CellKind.time when text.isNotEmpty && !isTime(text):
        _refuse('Write a time as HH:MM.');
        return;
      default:
        value = typedValue(text, _value);
    }
    _stop();
    if (value != _value) widget.folder.edit(widget.row, widget.column, value);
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
      final line = BorderSide(color: _invalid == null ? palette.focus : palette.error);
      return CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): _stop},
        child: CompositedTransformTarget(
          link: _anchor,
          child: OverlayPortal(
            controller: _errorPortal,
            overlayChildBuilder: (_) => _CellError(link: _anchor, message: _invalid ?? ''),
            child: Tooltip(
              message: _invalid ?? '',
              child: TextField(
                controller: editing,
                autofocus: true,
                // A phone opens its digits for a date or time typed in by hand.
                keyboardType: _kind == CellKind.date || _kind == CellKind.time
                    ? TextInputType.datetime
                    : null,
                onSubmitted: (_) => _keep(),
                onTapOutside: (_) => _keep(),
                style: TextStyle(fontSize: Font.ui, color: palette.text),
                decoration: InputDecoration(
                  isDense: true,
                  hintText: label,
                  contentPadding: const EdgeInsets.symmetric(
                    horizontal: Space.sm,
                    vertical: Space.sm,
                  ),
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
                              child: Icon(Icons.link, size: 15, color: palette.muted),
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
          ),
        ),
      );
    }
    final kind = _kind;
    if (kind == CellKind.check) {
      return Align(
        alignment: Alignment.centerLeft,
        child: Checkbox(
          value: _value == true,
          semanticLabel: '$label of ${widget.row.title}',
          activeColor: palette.accentFill,
          onChanged: (on) => widget.folder.edit(widget.row, widget.column, on ?? false),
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
            child: Icon(Icons.expand_more, size: 15, color: palette.faint),
          ),
        ],
      );
    }
    final shown = switch (kind) {
      CellKind.status => _value == null ? '' : statusLabel(cellText(_value)),
      CellKind.access => _value == null ? '' : accessLabel(cellText(_value)),
      CellKind.tags => tagsOf(widget.row.properties).join(', '),
      CellKind.date => dateWords(context, DateKind.date, cellText(_value)),
      CellKind.time => dateWords(context, DateKind.time, cellText(_value)),
      _ => cellText(_value),
    };
    final VoidCallback onPressed = switch (kind) {
      CellKind.status => () => _choose(statuses, 'No status'),
      CellKind.access => () => _choose(accessLevels, 'Clear'),
      // Lists and maps beyond tags and relations are kept as written; edit them on the page.
      CellKind.list => () {},
      _ => _start,
    };
    return Pressable(
      onPressed: kind == CellKind.list ? null : onPressed,
      label: '$label of ${widget.row.title}: ${shown.isEmpty ? 'empty' : shown}. Edit',
      radius: 0,
      child: ExcludeSemantics(
        child: kind == CellKind.status && shown.isNotEmpty
            ? Align(alignment: Alignment.centerLeft, child: StatusChip(shown))
            : Text(
                shown,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
      ),
    );
  }
}

// Why a cell's text was refused, under its editor. It floats over the rows below, so the
// edited row never grows.
class _CellError extends StatelessWidget {
  const _CellError({required this.link, required this.message});

  final LayerLink link;
  final String message;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Align(
      alignment: Alignment.topLeft,
      child: CompositedTransformFollower(
        link: link,
        targetAnchor: Alignment.bottomLeft,
        followerAnchor: Alignment.topLeft,
        offset: const Offset(0, Space.xxs),
        child: IgnorePointer(
          child: Semantics(
            liveRegion: true,
            child: Container(
              constraints: const BoxConstraints(maxWidth: _errorWidth),
              padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.xs),
              decoration: BoxDecoration(
                color: palette.raised,
                borderRadius: BorderRadius.circular(Space.radiusSm),
                border: Border.all(color: palette.border),
                boxShadow: Elevation.raised(palette),
              ),
              child: Text(
                message,
                style: TextStyle(
                  fontSize: Font.small,
                  color: palette.error,
                  decoration: TextDecoration.none,
                  fontWeight: FontWeight.w400,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

// A status or tag as a soft chip; `spoken` leads what screen readers say for it.
class StatusChip extends StatelessWidget {
  const StatusChip(this.label, {super.key, this.spoken = ''});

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
          borderRadius: BorderRadius.circular(Space.radiusSm),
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
