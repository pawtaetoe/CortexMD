// The List: a compact line per sub-page, its title then the properties the view shows,
// under a heading per value when the view groups by a property. A line opens its page; a
// relation's chips open theirs.
import 'package:flutter/material.dart';

import '../../folder/folder_rows.dart';
import '../../folder/saved_views.dart';
import '../../state/folder_state.dart';
import '../kit/app_icons.dart';
import '../kit/list_motion.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import '../page/property_fields.dart' show StatusChip;
import 'folder_table.dart';
import 'property_value.dart';
import 'relation_picker.dart';

const _lineHeight = 36.0;
const _headingHeight = 40.0;

// Stands for a group's heading among the lines' ids; no page path starts with it.
const _headingId = '\u0000';

class FolderList extends StatefulWidget {
  const FolderList({super.key, required this.folder, required this.links});

  final FolderState folder;
  final FolderLinks links;

  @override
  State<FolderList> createState() => _FolderListState();
}

class _FolderListState extends State<FolderList> {
  // A re-sorted line slides from where it showed; one new to the list fades in.
  late final _motion = ListMotion(
    extentOf: (id) => id.startsWith(_headingId) ? _heights.heading : _heights.line,
  );
  // The lines' and headings' heights at the reader's text size.
  var _heights = (line: _lineHeight, heading: _headingHeight);

  FolderState get folder => widget.folder;
  FolderLinks get links => widget.links;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([folder.rows, folder.view, folder.properties, folder.definitions]),
    builder: (context, _) {
      _heights = (
        line: lineHeight(context, _lineHeight),
        heading: MediaQuery.textScalerOf(context).scale(_headingHeight),
      );
      final rows = folder.rows.value;
      if (rows.isEmpty) {
        _motion.update(const {'': <String>[]});
        return const NoMatches();
      }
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
      // Grouped lines slide within one list, so a line moving between groups slides past
      // the headings.
      _motion.update({
        '': [
          for (final item in items)
            switch (item) {
              final RowGroup heading => '$_headingId${heading.value}',
              final FolderRow row => row.path,
              _ => '',
            },
        ],
      });
      return ListView.builder(
        itemCount: items.length,
        itemBuilder: (context, index) => switch (items[index]) {
          final RowGroup heading => _Heading(
            group: heading,
            byStatus: group == 'status',
            height: _heights.heading,
          ),
          final FolderRow row => MotionItem(
            key: ValueKey(row.path),
            motion: _motion,
            list: '',
            id: row.path,
            child: _Line(
              row: row,
              shown: shown,
              folder: folder,
              links: links,
              height: _heights.line,
            ),
          ),
          _ => const SizedBox.shrink(),
        },
      );
    },
  );
}

class _Heading extends StatelessWidget {
  const _Heading({required this.group, required this.byStatus, required this.height});

  final RowGroup group;
  // Whether the groups are statuses, shown in their colours.
  final bool byStatus;
  final double height;

  @override
  Widget build(BuildContext context) {
    final words = TextStyle(
      fontSize: Font.small,
      fontWeight: FontWeight.w600,
      color: Palette.of(context).muted,
    );
    return SizedBox(
      height: height,
      child: Semantics(
        header: true,
        child: Align(
          alignment: Alignment.bottomLeft,
          child: Padding(
            padding: const EdgeInsets.only(bottom: Space.tight),
            child: byStatus
                ? Row(
                    children: [
                      Flexible(
                        child: StatusChip(status: group.value, label: group.label),
                      ),
                      const SizedBox(width: Space.sm),
                      Text('${group.rows.length}', style: words),
                    ],
                  )
                : Text('${group.label}  ${group.rows.length}', style: words),
          ),
        ),
      ),
    );
  }
}

class _Line extends StatelessWidget {
  const _Line({
    required this.row,
    required this.shown,
    required this.folder,
    required this.links,
    required this.height,
  });

  final FolderRow row;
  final List<String> shown;
  final FolderState folder;
  final FolderLinks links;
  final double height;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final title = row.title.isEmpty ? 'Untitled' : row.title;
    return Container(
      height: height,
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: palette.border.withAlpha(140))),
      ),
      child: LayoutBuilder(
        builder: (context, room) => Row(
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
                      Icon(AppIcons.page, size: 15, color: palette.faint),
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
                    // An even share each, and two for the title.
                    constraints: BoxConstraints(maxWidth: room.maxWidth / (shown.length + 2)),
                    child: ClipRect(
                      child: PropertyValue(
                        row: row,
                        name: key,
                        onOpen: links.openPage,
                        defined: folder.schema.of(key),
                      ),
                    ),
                  ),
                ),
          ],
        ),
      ),
    );
  }
}
