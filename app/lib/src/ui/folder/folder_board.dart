// The Kanban board: a column per value of the grouping property (the five statuses always
// show), a card per sub-page. A card dragged to another column takes its value; "No …" clears
// it. A card opens its page; its menu moves it from the keyboard.
import 'package:flutter/material.dart';

import '../../folder/folder_rows.dart';
import '../../state/folder_state.dart';
import '../popup.dart';
import '../pressable.dart';
import '../tokens.dart';
import 'folder_table.dart';

const _columnWidth = 264.0;

class FolderBoard extends StatelessWidget {
  const FolderBoard({super.key, required this.folder, required this.onOpen});

  final FolderState folder;
  final ValueChanged<FolderRow> onOpen;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([folder.shown, folder.group]),
    builder: (context, _) {
      final key = folder.group.value;
      final groups = groupRows(folder.shown.value, key);
      return Scrollbar(
        child: ListView(
          scrollDirection: Axis.horizontal,
          children: [
            for (final group in groups)
              _Column(
                key: ValueKey(group.value),
                group: group,
                groups: groups,
                groupKey: key,
                folder: folder,
                onOpen: onOpen,
              ),
          ],
        ),
      );
    },
  );
}

class _Column extends StatelessWidget {
  const _Column({
    super.key,
    required this.group,
    required this.groups,
    required this.groupKey,
    required this.folder,
    required this.onOpen,
  });

  final RowGroup group;
  final List<RowGroup> groups;
  final String groupKey;
  final FolderState folder;
  final ValueChanged<FolderRow> onOpen;

  void _moveTo(FolderRow row, String value) =>
      folder.edit(row, groupKey, value.isEmpty ? null : value);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return DragTarget<FolderRow>(
      onWillAcceptWithDetails: (details) =>
          cellText(details.data.properties[groupKey]) != group.value,
      onAcceptWithDetails: (details) => _moveTo(details.data, group.value),
      builder: (context, candidates, _) => Container(
        width: _columnWidth,
        margin: const EdgeInsets.only(right: Space.md),
        padding: const EdgeInsets.all(Space.sm),
        decoration: BoxDecoration(
          color: candidates.isEmpty ? palette.sidebar : palette.hover,
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: candidates.isEmpty ? palette.border : palette.focus),
        ),
        child: Semantics(
          container: true,
          explicitChildNodes: true,
          label: '${group.label}, ${group.rows.length}',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(Space.xs, 2, Space.xs, Space.sm),
                child: ExcludeSemantics(
                  child: Row(
                    children: [
                      Expanded(
                        child: Text(
                          group.label,
                          style: TextStyle(
                            fontSize: Font.small,
                            fontWeight: FontWeight.w600,
                            color: palette.text,
                          ),
                        ),
                      ),
                      Text(
                        '${group.rows.length}',
                        style: TextStyle(fontSize: Font.small, color: palette.faint),
                      ),
                    ],
                  ),
                ),
              ),
              Expanded(
                child: ListView(
                  children: [
                    for (final row in group.rows)
                      _Card(
                        key: ValueKey(row.path),
                        row: row,
                        groups: groups,
                        current: group.value,
                        onOpen: onOpen,
                        onMove: (value) => _moveTo(row, value),
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Card extends StatelessWidget {
  const _Card({
    super.key,
    required this.row,
    required this.groups,
    required this.current,
    required this.onOpen,
    required this.onMove,
  });

  final FolderRow row;
  final List<RowGroup> groups;
  final String current;
  final ValueChanged<FolderRow> onOpen;
  final ValueChanged<String> onMove;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final tags = tagsOf(row.properties);
    final date = row.properties['date'];
    Widget card({bool lifted = false}) => Container(
      width: _columnWidth - 2 * Space.sm,
      padding: const EdgeInsets.all(Space.sm + 2),
      decoration: BoxDecoration(
        color: palette.raised,
        borderRadius: BorderRadius.circular(Space.radiusSm),
        border: Border.all(color: lifted ? palette.focus : palette.border),
        boxShadow: lifted
            ? const [BoxShadow(color: Color(0x261C1917), blurRadius: 16, offset: Offset(0, 6))]
            : null,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            '${row.icon == null ? '' : '${row.icon} '}${row.title.isEmpty ? 'Untitled' : row.title}',
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w500, color: palette.text),
          ),
          if (tags.isNotEmpty || date is String) ...[
            const SizedBox(height: 6),
            Wrap(
              spacing: 4,
              runSpacing: 4,
              children: [
                if (date is String) StatusChip(date),
                for (final tag in tags) StatusChip(tag),
              ],
            ),
          ],
        ],
      ),
    );
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: Draggable<FolderRow>(
        data: row,
        feedback: Material(type: MaterialType.transparency, child: card(lifted: true)),
        childWhenDragging: Opacity(opacity: 0.35, child: card()),
        child: Stack(
          children: [
            Pressable(
              onPressed: () => onOpen(row),
              label: 'Open ${row.title}',
              padding: EdgeInsets.zero,
              child: card(),
            ),
            Positioned(
              top: 2,
              right: 2,
              child: Builder(
                builder: (button) => Pressable(
                  onPressed: () => showMenuFrom(button, [
                    for (final group in groups)
                      if (group.value != current)
                        MenuEntry('Move to ${group.label}', () => onMove(group.value)),
                  ]),
                  label: 'Move ${row.title}',
                  padding: const EdgeInsets.all(4),
                  child: Icon(Icons.more_horiz, size: 15, color: palette.faint),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
