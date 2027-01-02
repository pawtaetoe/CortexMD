// A property's value as cards and list lines show it: a status, tags or choices as soft chips, a
// relation as page chips that open their pages, anything else as text. A relation naming
// no page shows its name, faint, and opens nothing.
import 'package:flutter/material.dart';

import '../../folder/folder_rows.dart';
import '../../folder/property_types.dart';
import '../../rust/api/saved_views.dart';
import '../kit/app_icons.dart';
import '../page/property_fields.dart' show DateKind, StatusChip, dateWords;
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'folder_table.dart';

typedef OpenPage = void Function(String path, String title);

class PropertyValue extends StatelessWidget {
  const PropertyValue({
    super.key,
    required this.row,
    required this.name,
    required this.onOpen,
    required this.defined,
  });

  final FolderRow row;
  final String name;
  final OpenPage onOpen;
  // The property as the page defines it; null when it doesn't.
  final PropertyDefinition? defined;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final value = row.properties[name];
    final label = columnLabel(name);
    return switch (kindOf(row, name, defined)) {
      CellKind.relation => RelationChips(pages: row.relations[name]!, onOpen: onOpen),
      CellKind.status => Semantics(
        label: '$label: ${statusLabel(cellText(value))}',
        excludeSemantics: true,
        child: StatusChip(status: cellText(value), label: statusLabel(cellText(value))),
      ),
      CellKind.select || CellKind.multi => Wrap(
        spacing: 4,
        runSpacing: 4,
        children: [for (final choice in pickedOf(value)) ValueChip(choice, spoken: '$label: ')],
      ),
      CellKind.tags => Wrap(
        spacing: 4,
        runSpacing: 4,
        children: [for (final tag in tagsOf(row.properties)) ValueChip(tag, spoken: '$label: ')],
      ),
      CellKind.check => Icon(
        value == true ? AppIcons.checkboxOn : AppIcons.checkboxOff,
        size: 15,
        color: palette.muted,
        semanticLabel: '$label: ${value == true ? 'checked' : 'not checked'}',
      ),
      CellKind.access => _text(context, '$label: ', accessLabel(cellText(value))),
      CellKind.date => _text(
        context,
        '$label: ',
        dateWords(context, DateKind.date, cellText(value)),
      ),
      CellKind.time => _text(
        context,
        '$label: ',
        dateWords(context, DateKind.time, cellText(value)),
      ),
      _ => _text(context, '$label: ', cellText(value)),
    };
  }

  Widget _text(BuildContext context, String spoken, String text) => Semantics(
    label: '$spoken$text',
    excludeSemantics: true,
    child: Text(
      text,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(fontSize: Font.small, color: Palette.of(context).muted),
    ),
  );
}

// The pages a relation names, each a chip that opens its page.
class RelationChips extends StatelessWidget {
  const RelationChips({super.key, required this.pages, required this.onOpen});

  final List<RelatedPage> pages;
  final OpenPage onOpen;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: 4,
    runSpacing: 4,
    children: [for (final page in pages) PageChip(page: page, onOpen: onOpen)],
  );
}

class PageChip extends StatelessWidget {
  const PageChip({super.key, required this.page, required this.onOpen});

  final RelatedPage page;
  final OpenPage onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final path = page.path;
    final title = page.title.isEmpty ? 'Untitled' : page.title;
    final chip = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (page.icon != null) ...[
          Text(page.icon!, style: const TextStyle(fontSize: Font.small)),
          const SizedBox(width: 3),
        ] else
          Padding(
            padding: const EdgeInsets.only(right: 3),
            child: Icon(
              AppIcons.linkedPage,
              size: 11,
              color: path == null ? palette.faint : palette.link,
            ),
          ),
        Flexible(
          child: Text(
            title,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: path == null
                ? TextStyle(
                    fontSize: Font.small,
                    color: palette.faint,
                    decoration: TextDecoration.lineThrough,
                    decorationColor: palette.faint,
                  )
                : palette.linkWords(Font.small),
          ),
        ),
      ],
    );
    final shape = BoxDecoration(
      color: palette.chip,
      borderRadius: BorderRadius.circular(Space.radius),
    );
    if (path == null) {
      return Semantics(
        label: '$title, no such page',
        excludeSemantics: true,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: Space.tight, vertical: 1),
          decoration: shape,
          child: chip,
        ),
      );
    }
    return Pressable(
      onPressed: () => onOpen(path, title),
      label: 'Open $title',
      fill: palette.chip,
      hoverFill: palette.selected,
      padding: const EdgeInsets.symmetric(horizontal: Space.tight, vertical: 1),
      child: ExcludeSemantics(child: chip),
    );
  }
}
