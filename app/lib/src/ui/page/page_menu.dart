// The tools over a page (docs/03 §4): History, and its ⋯ menu: show it as a document, Table
// or Kanban; Share… and Make into a space… for the user's own Server pages; move it into a
// space; and, for a space's owner, Move back to personal… (which archives the space).
import 'package:flutter/material.dart';

import '../../state/page_paths.dart';
import '../../state/page_views.dart';
import '../../state/workspace.dart';
import '../confirm.dart';
import '../folder/folder_view.dart';
import '../popup.dart';
import '../pressable.dart';
import '../share/share_dialog.dart';
import '../spaces/space_dialogs.dart';
import '../tokens.dart';

class PageTools extends StatelessWidget {
  const PageTools({super.key, required this.workspace, required this.path});

  final Workspace workspace;
  final String path;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Pressable(
          onPressed: workspace.openHistory,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(Icons.history, size: 15, color: palette.muted),
              const SizedBox(width: 4),
              Text(
                'History',
                style: TextStyle(fontSize: Font.ui - 1, color: palette.muted),
              ),
            ],
          ),
        ),
        const SizedBox(width: 2),
        Builder(
          builder: (button) => Pressable(
            onPressed: () => showMenuFrom(button, pageMenu(button, workspace, path)),
            label: 'Page menu',
            padding: const EdgeInsets.all(6),
            child: Icon(Icons.more_horiz, size: 16, color: palette.muted),
          ),
        ),
      ],
    );
  }
}

// The page menu's entries for the page at `path`.
List<MenuEntry?> pageMenu(BuildContext context, Workspace workspace, String path) {
  final side = sideOf(path);
  final title = workspace.sidebar.titleOf(path) ?? 'this page';
  final view = workspace.views.of(path).value;
  final space = side.startsWith('space:') ? workspace.spaceOf(side) : null;
  final movable = side == 'server'
      ? [
          for (final each in workspace.spaces.value)
            if (!each.archived && each.role != 'viewer') each,
        ]
      : const [];
  return [
    for (final each in PageMode.values)
      MenuEntry(
        'Show as ${pageViewName(each).toLowerCase()}',
        () => workspace.views.set(path, each),
        checked: each == view,
      ),
    if (side == 'server') ...[
      null,
      MenuEntry('Share…', () => showShareDialog(context, workspace, path)),
      MenuEntry('Make into a space…', () => showMakeSpace(context, workspace, path)),
      for (final each in movable)
        MenuEntry(
          'Move to ${each.name}',
          () => workspace.movePage(path, side: 'space:${each.slug}'),
        ),
    ],
    if (space != null && space.role == 'owner' && !space.archived) ...[
      null,
      MenuEntry('Move ${space.name} back to personal…', () async {
        final sure = await confirm(
          context,
          title: 'Move ${space.name} back to personal?',
          body:
              'Its pages, “$title” among them, are copied under a new page on your Server, '
              'and the space is archived.',
          action: 'Move back',
        );
        if (sure) await workspace.spaceToPersonal(space);
      }, destructive: true),
    ],
  ];
}
