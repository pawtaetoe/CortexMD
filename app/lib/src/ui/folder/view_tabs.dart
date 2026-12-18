// The saved views as tabs above a folder view: one opens on a press; its menu (⋯, or a
// right-click) renames, duplicates or deletes it. "Add a view" saves a new one in a chosen
// layout. A rename is typed in the tab itself: Enter keeps it, Esc drops it.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart' show failureWords;
import '../../folder/saved_views.dart';
import '../../rust/api/saved_views.dart';
import '../../state/folder_state.dart';
import '../../state/notices.dart';
import '../../state/page_views.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../kit/tokens.dart';

IconData layoutIcon(PageMode mode) => switch (mode) {
  PageMode.document => Icons.article_outlined,
  PageMode.table => Icons.table_chart_outlined,
  PageMode.kanban => Icons.view_kanban_outlined,
  PageMode.gallery => Icons.grid_view,
  PageMode.list => Icons.view_list_outlined,
  PageMode.calendar => Icons.calendar_month_outlined,
};

class ViewTabs extends StatefulWidget {
  const ViewTabs({super.key, required this.folder, required this.notices});

  final FolderState folder;
  // Where a deleted view's Undo shows.
  final Notices notices;

  @override
  State<ViewTabs> createState() => _ViewTabsState();
}

class _ViewTabsState extends State<ViewTabs> {
  // The tab being renamed, and what is typed.
  int? _renaming;
  final _name = TextEditingController();
  String? _problem;

  FolderState get _folder => widget.folder;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _startRename(int at) => setState(() {
    _renaming = at;
    _problem = null;
    _name.text = _folder.names.value[at];
    _name.selection = TextSelection(baseOffset: 0, extentOffset: _name.text.length);
  });

  void _keepRename() {
    final at = _renaming;
    if (at == null) return;
    final problem = _folder.nameProblem(at, _name.text);
    if (problem != null) {
      setState(() => _problem = problem);
      return;
    }
    _folder.rename(at, _name.text);
    setState(() => _renaming = null);
  }

  // Deleting is undone from the notice, which puts the view back where it was, even once the
  // page has closed.
  void _delete(int at) {
    final gone = _folder.delete(at);
    final notices = widget.notices;
    notices.say(
      'Deleted the view ${gone.name}.',
      actionLabel: 'Undo',
      action: () async {
        try {
          await _folder.restore(at, gone);
        } on Object catch (error) {
          notices.say(
            'Couldn’t put the view ${gone.name} back. ${failureWords(error)}',
            tone: NoticeTone.error,
          );
        }
      },
    );
  }

  // The view's layout is its own, so it is chosen here, not on the page.
  void _menu(BuildContext anchor, int at, {Offset? point}) {
    final layout = modeOf(_folder.layoutAt(at));
    showMenuFrom(anchor, [
      MenuEntry('Rename', () => _startRename(at), icon: Icons.edit_outlined),
      MenuEntry('Duplicate', () => _folder.duplicate(at), icon: Icons.copy_outlined),
      null,
      for (final mode in layoutNames.keys)
        MenuEntry(
          'Show as ${pageViewName(mode).toLowerCase()}',
          () => _folder.chooseLayoutAt(at, mode),
          icon: layoutIcon(mode),
          checked: mode == layout,
        ),
      null,
      MenuEntry('Delete', () => _delete(at), icon: Icons.delete_outline, destructive: true),
    ], at: point);
  }

  void _add(BuildContext anchor) => showMenuFrom(anchor, [
    for (final mode in layoutNames.keys)
      MenuEntry(pageViewName(mode), () => _folder.addView(mode), icon: layoutIcon(mode)),
  ]);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([_folder.names, _folder.open]),
      builder: (context, _) {
        final names = _folder.names.value;
        final open = _folder.open.value;
        return Semantics(
          container: true,
          label: 'Saved views',
          explicitChildNodes: true,
          child: DecoratedBox(
            decoration: BoxDecoration(
              border: Border(bottom: BorderSide(color: palette.border)),
            ),
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                children: [
                  for (final (at, name) in names.indexed)
                    if (at == _renaming)
                      _RenameField(
                        controller: _name,
                        problem: _problem,
                        onKeep: _keepRename,
                        onDrop: () => setState(() => _renaming = null),
                      )
                    else
                      _Tab(
                        name: name,
                        layout: at == open ? null : modeOf(_folder.layoutAt(at)),
                        folder: _folder,
                        open: at == open,
                        onOpen: () => _folder.openView(at),
                        onMenu: (anchor, point) => _menu(anchor, at, point: point),
                      ),
                  Builder(
                    builder: (anchor) => Pressable(
                      onPressed: () => _add(anchor),
                      label: 'Add a view',
                      padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 7),
                      child: ExcludeSemantics(
                        child: Row(
                          children: [
                            Icon(Icons.add, size: 15, color: palette.muted),
                            const SizedBox(width: Space.xs),
                            Text(
                              'Add a view',
                              style: TextStyle(fontSize: Font.ui, color: palette.muted),
                            ),
                          ],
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

class _Tab extends StatelessWidget {
  const _Tab({
    required this.name,
    required this.layout,
    required this.folder,
    required this.open,
    required this.onOpen,
    required this.onMenu,
  });

  final String name;
  // A closed view's layout; the open one's follows the view as it changes.
  final PageMode? layout;
  final FolderState folder;
  final bool open;
  final VoidCallback onOpen;
  final void Function(BuildContext anchor, Offset? point) onMenu;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Builder(
      // Only a right click; the tab's own buttons are the keyboard's and a screen reader's way.
      builder: (anchor) => GestureDetector(
        onSecondaryTapUp: (details) => onMenu(anchor, details.globalPosition),
        child: DecoratedBox(
          decoration: BoxDecoration(
            border: Border(
              bottom: BorderSide(color: open ? palette.text : Palette.clear, width: 2),
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              // The underline marks the open view; a fill would doubt it.
              Pressable(
                onPressed: onOpen,
                label: open ? '$name, open view' : 'Open the view $name',
                padding: const EdgeInsets.fromLTRB(Space.sm, 7, Space.xs, 7),
                child: ExcludeSemantics(
                  child: Row(
                    children: [
                      ValueSelector<SavedFolderView, PageMode>(
                        listenable: folder.view,
                        select: (view) => layout ?? modeOf(view.layout),
                        builder: (context, mode, _) => Icon(
                          layoutIcon(mode),
                          size: 15,
                          color: open ? palette.text : palette.muted,
                        ),
                      ),
                      const SizedBox(width: Space.tight),
                      Text(
                        name,
                        style: TextStyle(
                          fontSize: Font.ui,
                          fontWeight: open ? FontWeight.w600 : FontWeight.w400,
                          color: open ? palette.text : palette.muted,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              Pressable(
                onPressed: () => onMenu(anchor, null),
                label: 'More for the view $name',
                padding: const EdgeInsets.symmetric(horizontal: Space.xxs, vertical: 7),
                child: Icon(Icons.more_horiz, size: 15, color: palette.faint),
              ),
              const SizedBox(width: Space.xs),
            ],
          ),
        ),
      ),
    );
  }
}

class _RenameField extends StatelessWidget {
  const _RenameField({
    required this.controller,
    required this.problem,
    required this.onKeep,
    required this.onDrop,
  });

  final TextEditingController controller;
  final String? problem;
  final VoidCallback onKeep;
  final VoidCallback onDrop;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return SizedBox(
      width: 180,
      child: CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): onDrop},
        child: Tooltip(
          message: problem ?? '',
          child: TextField(
            controller: controller,
            autofocus: true,
            onSubmitted: (_) => onKeep(),
            onTapOutside: (_) => onKeep(),
            style: TextStyle(fontSize: Font.ui, color: palette.text),
            decoration: InputDecoration(
              isDense: true,
              labelText: 'View name',
              errorText: problem,
              contentPadding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.sm),
            ),
          ),
        ),
      ),
    );
  }
}
