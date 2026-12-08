// The Table: a row per sub-page, a column per property. A header sorts by its column
// (again to reverse); a cell edits in place: statuses and agent access from a menu, yes/no as
// a box, the rest as text (tags split at commas). Enter keeps an edit, Esc drops it.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../calendar/calendar_dates.dart';
import '../../folder/folder_rows.dart';
import '../../state/folder_state.dart';
import '../popup.dart';
import '../pressable.dart';
import '../tokens.dart';

const _titleWidth = 260.0;
const _cellWidth = 160.0;
const _rowHeight = 36.0;

class FolderTable extends StatelessWidget {
  const FolderTable({super.key, required this.folder, required this.onOpen});

  final FolderState folder;
  final ValueChanged<FolderRow> onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<List<FolderRow>>(
      valueListenable: folder.shown,
      builder: (context, rows, _) {
        final columns = tableColumns(folder.rows.value);
        final width = _titleWidth + columns.length * _cellWidth;
        return Scrollbar(
          child: SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: SizedBox(
              width: width,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  ValueListenableBuilder<FolderSort>(
                    valueListenable: folder.sort,
                    builder: (context, sort, _) => _Header(
                      columns: columns,
                      sort: sort,
                      onSort: (column) => folder.sort.value = sort.pressed(column),
                    ),
                  ),
                  Divider(height: 1, thickness: 1, color: palette.border),
                  Expanded(
                    child: rows.isEmpty
                        ? Padding(
                            padding: const EdgeInsets.all(Space.md),
                            child: Text(
                              'No sub-pages match the filter.',
                              style: TextStyle(fontSize: Font.ui, color: palette.muted),
                            ),
                          )
                        : ListView.builder(
                            itemExtent: _rowHeight,
                            itemCount: rows.length,
                            itemBuilder: (context, index) => _Row(
                              key: ValueKey(rows[index].path),
                              row: rows[index],
                              columns: columns,
                              folder: folder,
                              onOpen: onOpen,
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

class _Header extends StatelessWidget {
  const _Header({required this.columns, required this.sort, required this.onSort});

  final List<String> columns;
  final FolderSort sort;
  final ValueChanged<String> onSort;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    Widget heading(String key, String label, double width) {
      final sorted = sort.key == key;
      return SizedBox(
        width: width,
        child: Pressable(
          onPressed: () => onSort(key),
          label: sorted
              ? '$label, sorted ${sort.direction > 0 ? 'ascending' : 'descending'}'
              : 'Sort by $label',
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
                    sort.direction > 0 ? Icons.arrow_upward : Icons.arrow_downward,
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
  const _Row({
    super.key,
    required this.row,
    required this.columns,
    required this.folder,
    required this.onOpen,
  });

  final FolderRow row;
  final List<String> columns;
  final FolderState folder;
  final ValueChanged<FolderRow> onOpen;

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
              onPressed: () => onOpen(row),
              label: 'Open ${row.title}',
              child: Row(
                children: [
                  Text(row.icon ?? '', style: const TextStyle(fontSize: Font.ui)),
                  if (row.icon != null) const SizedBox(width: 6),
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
              child: FolderCell(row: row, column: key, folder: folder),
            ),
        ],
      ),
    );
  }
}

// One property of a row, edited in place.
class FolderCell extends StatefulWidget {
  const FolderCell({super.key, required this.row, required this.column, required this.folder});

  final FolderRow row;
  final String column;
  final FolderState folder;

  @override
  State<FolderCell> createState() => _FolderCellState();
}

class _FolderCellState extends State<FolderCell> {
  TextEditingController? _editing;
  String? _invalid;

  Object? get _value => widget.row.properties[widget.column];

  CellKind get _kind => cellKind(widget.column, _value);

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
        setState(() => _invalid = 'Write a date as YYYY-MM-DD.');
        return;
      case CellKind.time when text.isNotEmpty && !isTime(text):
        setState(() => _invalid = 'Write a time as HH:MM.');
        return;
      default:
        value = typedValue(text, _value);
    }
    _stop();
    if (value != _value) widget.folder.edit(widget.row, widget.column, value);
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

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final label = columnLabel(widget.column);
    final editing = _editing;
    if (editing != null) {
      return CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): _stop},
        child: Tooltip(
          message: _invalid ?? '',
          child: TextField(
            controller: editing,
            autofocus: true,
            onSubmitted: (_) => _keep(),
            onTapOutside: (_) => _keep(),
            style: TextStyle(fontSize: Font.ui, color: palette.text),
            decoration: InputDecoration(
              isDense: true,
              labelText: null,
              hintText: label,
              errorText: _invalid,
              errorStyle: const TextStyle(fontSize: 0, height: 0),
              contentPadding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 9),
              border: OutlineInputBorder(
                borderSide: BorderSide(color: _invalid == null ? palette.focus : palette.error),
              ),
              focusedBorder: OutlineInputBorder(
                borderSide: BorderSide(color: _invalid == null ? palette.focus : palette.error),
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
    final shown = switch (kind) {
      CellKind.status => _value == null ? '' : statusLabel(cellText(_value)),
      CellKind.access => _value == null ? '' : accessLabel(cellText(_value)),
      CellKind.tags => tagsOf(widget.row.properties).join(', '),
      _ => cellText(_value),
    };
    final VoidCallback onPressed = switch (kind) {
      CellKind.status => () => _choose(statuses, 'No status'),
      CellKind.access => () => _choose(accessLevels, 'Clear'),
      // Lists and maps beyond tags are kept as written; edit them on the page.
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

// A status as a soft chip.
class StatusChip extends StatelessWidget {
  const StatusChip(this.label, {super.key});

  final String label;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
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
    );
  }
}
