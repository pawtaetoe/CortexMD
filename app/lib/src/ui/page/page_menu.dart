// The tools over a page (docs/03 §4): History, Share, and its ⋯ menu, the one menu a page has,
// opened from the page's ⋯, a sidebar row's ⋯, a right-click on the row or a long press on
// a phone. Its groups: open, the outline, edit and Move to Bin, the properties, the strips for
// the page's layout, the notes' width and the page's font and text size, the agent entries
// (access and asking for a review), then a More submenu of the file's own entries. Pages
// that can't change offer only what leaves them as they are; a page shared with the user
// can't be moved, renamed, duplicated or binned.
import 'package:flutter/material.dart';

import '../../folder/folder_rows.dart' show accessHints, accessLevels;
import '../../state/agent_review.dart';
import '../../state/appearance.dart';
import '../../state/page_actions.dart';
import '../../state/page_paths.dart';
import '../../state/page_views.dart';
import '../../state/settings_part.dart';
import '../../state/workspace.dart';
import '../confirm.dart';
import '../../folder/saved_views.dart';
import '../kit/app_icons.dart';
import '../layout.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../share/share_dialog.dart';
import '../spaces/space_dialogs.dart';
import '../kit/tokens.dart';
import 'look_names.dart';
import 'page_outline.dart';
import 'move_picker.dart';
import 'property_bar.dart';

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
        // A calendar page opens as its calendar from here, as from its menu.
        ValueListenableBuilder(
          valueListenable: workspace.calendar.list.calendars,
          builder: (context, _, _) => workspace.calendar.list.infoOf(path) == null
              ? const SizedBox.shrink()
              : Pressable(
                  onPressed: () => workspace.openCalendarOnly(path),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Icon(AppIcons.calendar, size: 15, color: palette.muted),
                      const SizedBox(width: 4),
                      Text(
                        'Open as calendar',
                        style: TextStyle(fontSize: Font.ui - 1, color: palette.muted),
                      ),
                    ],
                  ),
                ),
        ),
        Pressable(
          onPressed: workspace.openHistory,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(AppIcons.history, size: 15, color: palette.muted),
              const SizedBox(width: 4),
              Text(
                'History',
                style: TextStyle(fontSize: Font.ui - 1, color: palette.muted),
              ),
            ],
          ),
        ),
        if (canShare(path))
          Pressable(
            onPressed: () => showShareDialog(context, workspace, path),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(AppIcons.share, size: 15, color: palette.muted),
                const SizedBox(width: 4),
                Text(
                  'Share',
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
            padding: const EdgeInsets.all(Space.tight),
            child: Icon(AppIcons.more, size: 16, color: palette.muted),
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
  final computer = onComputer(context);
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
      if (workspace.calendar.list.infoOf(path) != null)
        MenuEntry('Open as calendar', () => workspace.openCalendarOnly(path)),
    ],
    // Its headings, while it is open in an editor.
    [
      if (workspace.pages.editorOf(path) != null)
        MenuEntry('Outline…', () => showOutline(context, workspace.pages, path)),
    ],
    [
      if (workspace.offersShare(path))
        MenuEntry('Share…', () => sharePage(context, workspace, path)),
    ],
    [
      // A personal shortcut, so read-only pages take it too.
      MenuEntry(
        workspace.pins.has(path) ? 'Unpin from sidebar' : 'Pin to sidebar',
        () => workspace.pins.toggle(path),
      ),
      if (placed) MenuEntry('Duplicate', () => workspace.duplicatePage(path)),
      if (placed && workspace.canSaveAsTemplate(path))
        MenuEntry('Save as template', () => workspace.saveAsTemplate(path)),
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
    // Last, away from the rest.
    [if (placed) MenuEntry('Move to Bin', () => workspace.binPage(path), destructive: true)],
    ..._properties(context, workspace, path, writes: writes),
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
      MenuChoices<PageMode>(
        label: 'Layout',
        values: PageMode.values,
        nameOf: pageViewName,
        spokenOf: (mode) => 'Show as ${pageViewName(mode).toLowerCase()}',
        chosen: view,
        onChosen: (mode) => workspace.views.set(path, mode),
      ),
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
    // For people running agents, so after the everyday groups and a divider.
    _agent(context, workspace, path, writes: writes),
    // The file's own entries, out of the everyday ones; a phone's vault is private to the app.
    [
      MenuEntry(
        'More…',
        () => showMenuFrom(context, [
          MenuEntry('Copy location', () => workspace.copyPath(path)),
          MenuEntry('Copy page contents', () => workspace.copyContents(path)),
          if (computer) MenuEntry('Show in file manager', () => workspace.showInFileManager(path)),
        ]),
      ),
    ],
    // Why it can't change, when it can't, and how to leave a share, then when it last changed
    // and how long it is.
    [
      MenuNote(
        lines: [
          ?workspace.readOnlyReason(path),
          if (isSharedRoot(path)) 'To leave this share, ask its owner to remove you.',
          ?_typeLine(workspace, path),
        ],
        later: _facts(context, workspace, path),
      ),
    ],
  ];
  return [
    for (final (at, group) in groups.where((group) => group.isNotEmpty).indexed) ...[
      if (at > 0) null,
      ...group,
    ],
  ];
}

// Share…, from the page's menu or the palette: the Share dialog. A page of This device can't be
// shared where it is, so there it offers the move to Synced, or the server that takes first.
Future<void> sharePage(BuildContext context, Workspace workspace, String path) async {
  if (canShare(path)) return showShareDialog(context, workspace, path);
  if (workspace.serverShown) {
    final move = await confirm(
      context,
      title: 'Move this page to Synced to share it?',
      body:
          'Pages on This device stay on this device, so they can’t be shared. Moving '
          '“${workspace.sidebar.titleOf(path) ?? 'Untitled'}” to Synced sends it to your server.',
      action: 'Move to Synced',
      destructive: false,
    );
    if (move) await workspace.movePage(path, side: 'server');
    return;
  }
  final settings = await confirm(
    context,
    title: 'Sharing needs a server',
    body: 'Set one up in Settings, then move this page to Synced.',
    action: 'Open Settings',
    destructive: false,
  );
  if (settings) workspace.openSettings(SettingsPart.server);
}

// The open page's properties, each with its value, opening its choices, picker or field
// under the title; then Add property…, listing those it can add. Pages not open in an editor
// list none, and a page that can't change shows its values greyed out.
List<List<MenuItem>> _properties(
  BuildContext context,
  Workspace workspace,
  String path, {
  required bool writes,
}) {
  final values = workspace.pages.propertiesOf(path);
  if (values == null) return const [];
  final schema = workspace.pages.schemaOf(path);
  final defined = schema?.definitions.value ?? const [];
  final (:shown, :missing) = offeredProperties(values, defined: defined);
  return [
    [
      if (shown.isNotEmpty) const MenuHeading('Properties'),
      for (final key in shown)
        MenuEntry(
          propertyLabel(key),
          () => workspace.pages.editProperty(path, key),
          value: switch (propertyWords(context, key, values[key], schema?.of(key))) {
            '' => 'Empty',
            final words => words,
          },
          enabled: writes,
        ),
    ],
    // One entry, so the menu stays short; it lists them from the same place.
    [
      if (writes && (missing.isNotEmpty || schema != null))
        MenuEntry(
          'Add property…',
          () => showMenuFrom(context, [
            const MenuHeading('Add property'),
            for (final key in missing)
              MenuEntry(propertyLabel(key), () => workspace.pages.editProperty(path, key)),
            if (schema != null)
              MenuEntry(
                'New property…',
                () => workspace.pages.editProperty(path, newPropertyKey),
                icon: AppIcons.add,
              ),
          ]),
        ),
    ],
  ];
}

// What agents may do with the open page: its Agent access, which reads Read only until set
// (docs/01 §2, Safe Default), and asking one for a review. Pages not open in an editor list
// none, and a page that can't change shows its access greyed out and offers no review.
List<MenuItem> _agent(
  BuildContext context,
  Workspace workspace,
  String path, {
  required bool writes,
}) {
  final values = workspace.pages.propertiesOf(path);
  if (values == null) return const [];
  final policy = values['write_policy'];
  final level = policy is String && accessHints.containsKey(policy) ? policy : 'human_locked';
  return [
    const MenuHeading('Agent'),
    MenuEntry(
      'Agent access',
      () => showMenuFrom(context, [
        const MenuHeading('Agent access'),
        for (final (value, label) in accessLevels)
          MenuEntry(
            label,
            () => workspace.setAgentAccess(path, value),
            checked: value == level,
            hint: accessHints[value],
          ),
      ]),
      value: accessLevels.firstWhere((each) => each.$1 == level).$2,
      hint: 'Let an AI assistant read or edit this page',
      enabled: writes,
    ),
    if (workspace.canRequestReview(path))
      MenuEntry(
        'Request agent review…',
        () => showMenuFrom(context, [
          const MenuHeading('Request agent review'),
          for (final mode in ReviewMode.values)
            MenuEntry(mode.label, () => workspace.requestAgentReview(path, mode), hint: mode.hint),
        ]),
      ),
  ];
}

// The page's type, which isn't edited here; none when it has none.
String? _typeLine(Workspace workspace, String path) =>
    switch (workspace.pages.propertiesOf(path)?['type']) {
      final String type when type.trim().isNotEmpty => 'Type: ${type.trim()}',
      _ => null,
    };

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
