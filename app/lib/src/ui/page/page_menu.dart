// The tools over a page (docs/03 §4): History, and its ⋯ menu, the one menu a page has,
// opened from the page's ⋯, a sidebar row's ⋯, a right-click on the row or a long press on
// a phone. Its groups follow the React app's PageMenu: open, copy, edit, history, then the
// page's views, the strips for the notes' width and the page's font and text size, and Move
// to Bin last. Pages that can't change offer only what leaves them as
// they are; a page shared with the user can't be moved, renamed, duplicated or binned.
import 'dart:io';

import 'package:flutter/material.dart';

import '../../state/appearance.dart';
import '../../state/page_actions.dart';
import '../../state/page_paths.dart';
import '../../state/page_views.dart';
import '../../state/workspace.dart';
import '../confirm.dart';
import '../../folder/saved_views.dart';
import '../layout.dart';
import '../popup.dart';
import '../pressable.dart';
import '../share/share_dialog.dart';
import '../spaces/space_dialogs.dart';
import '../tokens.dart';
import 'look_names.dart';
import 'move_picker.dart';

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

// The page menu's entries for the page at `path`, in groups split by dividers.
List<MenuItem?> pageMenu(BuildContext context, Workspace workspace, String path) {
  final side = sideOf(path);
  final listed = workspace.sidebar.titleOf(path);
  final title = listed ?? 'this page';
  final view = workspace.views.of(path).value;
  final space = side.startsWith('space:') ? workspace.spaceOf(side) : null;
  final server = side == 'server';
  final writes = workspace.writable(path);
  // A page shared with the user stays where its sharer put it.
  final placed = writes && !isSharedRoot(path);
  final movable = server
      ? [
          for (final each in workspace.spaces.value)
            if (!each.archived && each.role != 'viewer') each,
        ]
      : const [];
  final appearance = workspace.appearance;
  final fonts = workspace.pageFonts;
  final groups = <List<MenuItem>>[
    // A conflict copy leads with settling it.
    [
      if (workspace.conflicts.canCompare(path))
        MenuEntry('Compare with original…', () => workspace.conflicts.compareWithOriginal(path)),
    ],
    // Tabs are the desktop layout's.
    [
      if (!isPhone(context))
        MenuEntry('Open in new tab', () => workspace.openInNewTab(path, listed ?? 'Untitled')),
    ],
    [if (server) MenuEntry('Share…', () => showShareDialog(context, workspace, path))],
    [
      MenuEntry('Copy file path', () => workspace.copyPath(path)),
      MenuEntry('Copy page contents', () => workspace.copyContents(path)),
    ],
    // The file itself, on its own past a divider; a phone's vault is private to the app.
    [
      if (_desktop(context))
        MenuEntry('Show in file manager', () => workspace.showInFileManager(path)),
    ],
    [
      // A personal shortcut, so read-only pages take it too.
      MenuEntry(
        workspace.pins.has(path) ? 'Unpin from sidebar' : 'Pin to sidebar',
        () => workspace.pins.toggle(path),
      ),
      if (placed) MenuEntry('Duplicate', () => workspace.duplicatePage(path)),
      if (placed) MenuEntry('Rename', () => workspace.renamePage(path)),
      if (writes) MenuEntry('Add sub-page', () => workspace.newSubPage(path)),
      if (placed) MenuEntry('Move to…', () => showMovePicker(context, workspace, path)),
      if (server && writes && !workspace.guest)
        MenuEntry('Make into a space…', () => showMakeSpace(context, workspace, path)),
      for (final each in movable)
        MenuEntry(
          'Move to ${each.name}',
          () => workspace.movePage(path, side: 'space:${each.slug}'),
        ),
    ],
    [if (writes) MenuEntry('Version history', () => workspace.showHistory(path))],
    [
      for (final each in PageMode.values)
        MenuEntry(
          'Show as ${pageViewName(each).toLowerCase()}',
          () => workspace.views.set(path, each),
          checked: each == view,
        ),
    ],
    [
      if (space != null && space.role == 'owner' && !space.archived)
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
    // How it reads, which never changes its file: the width is every note's, the font and
    // text size this page's.
    [
      MenuChoices<PageWidth>(
        label: 'Page width',
        values: PageWidth.values,
        nameOf: widthName,
        spokenOf: widthSpoken,
        chosen: appearance.width.value,
        onChosen: appearance.setWidth,
      ),
      MenuChoices<NoteFont>(
        label: 'Font',
        values: NoteFont.values,
        nameOf: fontName,
        spokenOf: fontSpoken,
        chosen: fonts.fontOf(path),
        onChosen: (font) => fonts.chooseFont(path, font),
      ),
      MenuChoices<TextSize>(
        label: 'Text size',
        values: TextSize.values,
        nameOf: sizeName,
        spokenOf: sizeSpoken,
        chosen: fonts.sizeOf(path),
        onChosen: (size) => fonts.chooseSize(path, size),
      ),
    ],
    // Last, away from the rest.
    [if (placed) MenuEntry('Move to Bin', () => workspace.binPage(path), destructive: true)],
    // Why it can't change, when it can't, then when it last did and how long it is.
    [
      MenuNote(lines: [?workspace.readOnlyReason(path)], later: _facts(context, workspace, path)),
    ],
  ];
  return [
    for (final (at, group) in groups.where((group) => group.isNotEmpty).indexed) ...[
      if (at > 0) null,
      ...group,
    ],
  ];
}

// A computer's, not a phone's or tablet's, whose vaults are private to the app.
bool _desktop(BuildContext context) =>
    !isPhone(context) && !(Platform.isAndroid || Platform.isIOS);

// "Last edited …" and the word count; none when the page can't be read.
Future<List<String>> _facts(BuildContext context, Workspace workspace, String path) async {
  final words = MaterialLocalizations.of(context);
  try {
    final facts = await workspace.backend.pageInfo(path);
    final at = DateTime.fromMillisecondsSinceEpoch(facts.modified * 1000);
    final time = words.formatTimeOfDay(TimeOfDay.fromDateTime(at));
    return [
      'Last edited ${words.formatMediumDate(at)}, $time',
      '${facts.words} ${facts.words == 1 ? 'word' : 'words'}',
    ];
  } on Object {
    return const [];
  }
}
