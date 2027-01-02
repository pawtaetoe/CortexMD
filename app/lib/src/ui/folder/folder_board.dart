// The Kanban board: a column per value of the grouping property (the five statuses, or every
// choice of a select the page defines, always show), a card per sub-page with the properties the view shows. A card dragged to another
// column takes its value; "No …" clears it. A card opens its page; its menu moves it from
// the keyboard. "New" at a column's foot adds a page that starts with the column's value.
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../folder/folder_rows.dart';
import '../../folder/saved_views.dart';
import '../../state/folder_state.dart';
import '../kit/app_icons.dart';
import '../kit/app_scroll.dart';
import '../kit/held_draggable.dart';
import '../kit/list_motion.dart';
import '../page/property_fields.dart' show StatusChip;
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import '../layout.dart';
import 'new_page_button.dart';
import 'property_value.dart';
import 'relation_picker.dart';

const _columnWidth = 264.0;
// A card's title line as a share of its size.
const _titleLine = 1.25;

// The key a view groups by: its own, or status.
String groupOf(FolderState folder) => folder.view.value.group ?? 'status';

class FolderBoard extends StatefulWidget {
  const FolderBoard({super.key, required this.folder, required this.links});

  final FolderState folder;
  final FolderLinks links;

  @override
  State<FolderBoard> createState() => _FolderBoardState();
}

class _FolderBoardState extends State<FolderBoard> {
  // A card that changes column fades in there; one that shifts in its column slides.
  final _motion = ListMotion();
  final _columns = ScrollController();

  @override
  void dispose() {
    _columns.dispose();
    super.dispose();
  }

  FolderState get folder => widget.folder;
  FolderLinks get links => widget.links;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([folder.rows, folder.view, folder.properties, folder.definitions]),
    builder: (context, _) {
      final key = groupOf(folder);
      final groups = groupRows(folder.rows.value, key, folder.schema.of(key)?.choices ?? const []);
      _motion.update({
        for (final group in groups) group.value: [for (final row in group.rows) row.path],
      });
      final shown = [
        for (final each in shownKeys(folder.view.value, folder.properties.value))
          if (each != key) each,
      ];
      return AppScrollbar(
        controller: _columns,
        child: ListView(
          controller: _columns,
          scrollDirection: Axis.horizontal,
          children: [
            for (final group in groups)
              _Column(
                key: ValueKey(group.value),
                group: group,
                groups: groups,
                groupKey: key,
                shown: shown,
                folder: folder,
                links: links,
                motion: _motion,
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
    required this.shown,
    required this.folder,
    required this.links,
    required this.motion,
  });

  final ListMotion motion;
  final RowGroup group;
  final List<RowGroup> groups;
  final String groupKey;
  final List<String> shown;
  final FolderState folder;
  final FolderLinks links;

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
          color: palette.codeFill,
          borderRadius: BorderRadius.circular(Space.radiusLg),
          border: Border.all(
            color: candidates.isEmpty ? palette.focus.withAlpha(0) : palette.focus,
          ),
        ),
        child: Semantics(
          container: true,
          explicitChildNodes: true,
          label: '${group.label}, ${group.rows.length}',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(Space.xs, Space.xxs, Space.xs, Space.sm),
                child: ExcludeSemantics(
                  child: Row(
                    children: [
                      Expanded(
                        child: groupOf(folder) == 'status'
                            ? Align(
                                alignment: Alignment.centerLeft,
                                child: StatusChip(status: group.value, label: group.label),
                              )
                            : Text(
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
                      MotionItem(
                        key: ValueKey(row.path),
                        motion: motion,
                        list: group.value,
                        id: row.path,
                        child: _Card(
                          row: row,
                          shown: shown,
                          folder: folder,
                          groups: groups,
                          current: group.value,
                          links: links,
                          onMove: (value) => _moveTo(row, value),
                        ),
                      ),
                  ],
                ),
              ),
              // The page starts in this column; "No …" has no value to start with.
              NewPageButton(
                links: links,
                properties: group.value.isEmpty ? const {} : {groupKey: group.value},
                into: group.label,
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
    required this.row,
    required this.shown,
    required this.folder,
    required this.groups,
    required this.current,
    required this.links,
    required this.onMove,
  });

  final FolderRow row;
  final List<String> shown;
  final FolderState folder;
  final List<RowGroup> groups;
  final String current;
  final FolderLinks links;
  final ValueChanged<String> onMove;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final present = [
      for (final key in shown)
        if (cellText(row.properties[key]).isNotEmpty) key,
    ];
    Future<void> moveMenu(BuildContext anchor) => showMenuFrom(anchor, [
      for (final group in groups)
        if (group.value != current) MenuEntry('Move to ${group.label}', () => onMove(group.value)),
    ]);
    // The title's first line is level with the ⋯ beside it, as far from the card's top as its
    // words are from the side.
    const inset = Space.sm + Space.xxs;
    final line = MediaQuery.textScalerOf(context).scale(Font.ui) * _titleLine;
    final level = math.max(0.0, (minHit(context) - line) / 2);
    final body = Container(
      width: _columnWidth - 2 * Space.sm,
      padding: EdgeInsets.fromLTRB(inset, math.max(Space.xxs, inset - level), Space.xxs, inset),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              // Whole, as names can differ only at their ends.
              Expanded(
                child: Padding(
                  padding: EdgeInsets.only(top: level),
                  child: Text(
                    '${row.icon == null ? '' : '${row.icon} '}'
                    '${row.title.isEmpty ? 'Untitled' : row.title}',
                    style: TextStyle(
                      fontSize: Font.ui,
                      height: _titleLine,
                      fontWeight: FontWeight.w500,
                      color: palette.text,
                    ),
                  ),
                ),
              ),
              Builder(
                builder: (button) => Pressable(
                  onPressed: () => moveMenu(button),
                  label: 'Move ${row.title}',
                  padding: const EdgeInsets.all(Space.xs),
                  child: Icon(AppIcons.more, size: 15, color: palette.faint),
                ),
              ),
            ],
          ),
          if (present.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: Space.tight, right: Space.sm),
              child: Wrap(
                spacing: 4,
                runSpacing: 4,
                children: [
                  for (final key in present)
                    PropertyValue(
                      row: row,
                      name: key,
                      onOpen: links.openPage,
                      defined: folder.schema.of(key),
                    ),
                ],
              ),
            ),
        ],
      ),
    );
    Widget card(Widget child, {bool held = false}) => DecoratedBox(
      decoration: BoxDecoration(
        color: palette.lifted,
        borderRadius: BorderRadius.circular(Space.radiusCard),
        boxShadow: held ? Elevation.raised(palette) : Elevation.lift(palette),
      ),
      child: child,
    );
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: HeldDraggable<FolderRow>(
        data: row,
        feedback: Material(type: MaterialType.transparency, child: card(body, held: true)),
        childWhenDragging: Opacity(opacity: 0.35, child: card(body)),
        // The Menu key or Shift+F10 on the card or its ⋯ opens the same menu.
        child: Builder(
          builder: (cardContext) => CallbackShortcuts(
            bindings: {
              const SingleActivator(LogicalKeyboardKey.contextMenu): () => moveMenu(cardContext),
              const SingleActivator(LogicalKeyboardKey.f10, shift: true): () =>
                  moveMenu(cardContext),
            },
            child: card(
              Pressable(
                onPressed: () => links.openRow(row),
                label: 'Open ${row.title}',
                padding: EdgeInsets.zero,
                radius: Space.radiusCard,
                child: body,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
