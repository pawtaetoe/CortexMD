// The List: a compact line per sub-page, its title then the properties the view shows,
// under a heading per value when the view groups by a property. A line opens its page; a
// relation's chips open theirs.
import 'package:flutter/material.dart';

import '../../folder/folder_rows.dart';
import '../../folder/saved_views.dart';
import '../../state/folder_state.dart';
import '../pressable.dart';
import '../tokens.dart';
import 'folder_table.dart';
import 'property_value.dart';
import 'relation_picker.dart';

const _lineHeight = 36.0;
const _headingHeight = 40.0;

class FolderList extends StatelessWidget {
  const FolderList({super.key, required this.folder, required this.links});

  final FolderState folder;
  final FolderLinks links;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([folder.rows, folder.view, folder.properties]),
    builder: (context, _) {
      final rows = folder.rows.value;
      if (rows.isEmpty) return const NoMatches();
      final view = folder.view.value;
      final group = view.group;
      final shown = [
        for (final key in shownKeys(view, folder.properties.value))
          if (key != group) key,
      ];
      // Headings and lines in one list, so a long folder builds only what shows.
      final items = <Object>[
        if (group == null)
          ...rows
        else
          for (final each in groupRows(rows, group))
            if (each.rows.isNotEmpty) ...[each, ...each.rows],
      ];
      return ListView.builder(
        itemCount: items.length,
        itemBuilder: (context, index) => switch (items[index]) {
          final RowGroup heading => _Heading(group: heading),
          final FolderRow row => _Line(
            key: ValueKey(row.path),
            row: row,
            shown: shown,
            links: links,
          ),
          _ => const SizedBox.shrink(),
        },
      );
    },
  );
}

class _Heading extends StatelessWidget {
  const _Heading({required this.group});

  final RowGroup group;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return SizedBox(
      height: _headingHeight,
      child: Semantics(
        header: true,
        child: Align(
          alignment: Alignment.bottomLeft,
          child: Padding(
            padding: const EdgeInsets.only(bottom: 6),
            child: Text(
              '${group.label}  ${group.rows.length}',
              style: TextStyle(
                fontSize: Font.small,
                fontWeight: FontWeight.w600,
                color: palette.muted,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _Line extends StatelessWidget {
  const _Line({super.key, required this.row, required this.shown, required this.links});

  final FolderRow row;
  final List<String> shown;
  final FolderLinks links;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final title = row.title.isEmpty ? 'Untitled' : row.title;
    return Container(
      height: _lineHeight,
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: palette.border.withAlpha(140))),
      ),
      child: Row(
        children: [
          Expanded(
            child: Pressable(
              onPressed: () => links.openRow(row),
              label: 'Open $title',
              child: Row(
                children: [
                  if (row.icon != null) ...[
                    Text(row.icon!, style: const TextStyle(fontSize: Font.ui)),
                    const SizedBox(width: 6),
                  ] else ...[
                    Icon(Icons.description_outlined, size: 15, color: palette.faint),
                    const SizedBox(width: 6),
                  ],
                  Expanded(
                    child: Text(
                      title,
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
          for (final key in shown)
            if (cellText(row.properties[key]).isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(left: Space.md),
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 180),
                  child: ClipRect(
                    child: PropertyValue(row: row, name: key, onOpen: links.openPage),
                  ),
                ),
              ),
        ],
      ),
    );
  }
}
