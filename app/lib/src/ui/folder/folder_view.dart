// A page's sub-pages as a Table, Kanban board, Gallery, List or Calendar (docs/03 §4 item 3),
// under the page's saved views as tabs: searched, filtered, sorted and grouped by vault-core,
// edited in place. Each row and card opens its page. A change to the view redraws the view's
// body, not the title, tabs or toolbar; an edit redraws its row.
import 'dart:async';

import 'package:flutter/material.dart';

import '../../folder/folder_rows.dart';
import '../../folder/saved_views.dart';
import '../../rust/api/saved_views.dart';
import '../../state/folder_calendar.dart';
import '../../state/folder_state.dart';
import '../../state/page_views.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import '../settings/settings_parts.dart';
import 'folder_board.dart';
import 'folder_calendar.dart';
import 'folder_gallery.dart';
import 'folder_list.dart';
import 'folder_table.dart';
import 'new_page_button.dart';
import 'relation_picker.dart';
import 'view_editors.dart';
import 'view_tabs.dart';

// The least height a view's body gets; with less room under the header, the whole view scrolls.
const _minBody = 320.0;

class FolderView extends StatefulWidget {
  const FolderView({
    super.key,
    required this.workspace,
    required this.path,
    required this.title,
    required this.view,
  });

  final Workspace workspace;
  final String path;
  final String title;
  final PageMode view;

  @override
  State<FolderView> createState() => _FolderViewState();
}

class _FolderViewState extends State<FolderView> {
  late final FolderState _folder;
  late final StreamSubscription<List<String>> _changes;
  late final FolderLinks _links;

  Workspace get _workspace => widget.workspace;

  @override
  void initState() {
    super.initState();
    _folder = FolderState(
      _workspace.backend,
      widget.path,
      layout: widget.view,
      openName: _workspace.openViews.of(widget.path).value,
    );
    _folder.onLayout = (mode) => _workspace.views.set(widget.path, mode);
    _folder.onOpened = (name) => _workspace.openViews.set(widget.path, name);
    _folder.onLateFailure = _workspace.notices.error;
    _links = FolderLinks.of(context, _workspace, _folder);
    unawaited(_folder.load());
    _changes = _workspace.vaultChanges.listen(_folder.changed);
  }

  // A layout chosen from the page menu or the strip: the open view takes it.
  @override
  void didUpdateWidget(FolderView old) {
    super.didUpdateWidget(old);
    if (widget.view != old.view) _folder.chooseLayout(widget.view);
  }

  @override
  void dispose() {
    _changes.cancel();
    _folder.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final side = viewSide(context);
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: '${widget.title}, ${pageViewName(widget.view).toLowerCase()}',
      child: CustomScrollView(
        slivers: [
          SliverPadding(
            padding: EdgeInsets.fromLTRB(side, pageTopRoom(context), side, 0),
            sliver: SliverToBoxAdapter(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Semantics(
                    header: true,
                    child: Text(
                      widget.title.isEmpty ? 'Untitled' : widget.title,
                      style: Font.titleStyle(palette.text),
                    ),
                  ),
                  const SizedBox(height: Space.md),
                  ViewTabs(folder: _folder, notices: _workspace.notices),
                  const SizedBox(height: Space.md),
                  _Toolbar(workspace: _workspace, path: widget.path, folder: _folder),
                  _Notices(folder: _folder),
                ],
              ),
            ),
          ),
          SliverPadding(
            padding: EdgeInsets.fromLTRB(side, 0, side, Space.lg),
            sliver: SliverLayoutBuilder(
              builder: (context, constraints) {
                // The body fills the room under the header, at least _minBody.
                final room =
                    constraints.viewportMainAxisExtent -
                    constraints.precedingScrollExtent -
                    Space.lg;
                // A calendar needs more to show a month's chips; the view scrolls as one for it,
                // rather than the calendar scrolling inside.
                return SliverToBoxAdapter(
                  child: ValueSelector<SavedFolderView, bool>(
                    listenable: _folder.view,
                    select: (view) => modeOf(view.layout) == PageMode.calendar,
                    builder: (context, calendar, child) {
                      final least = calendar ? calendarLeastHeight(context) : _minBody;
                      return SizedBox(height: room < least ? least : room, child: child);
                    },
                    child: ValueListenableBuilder<FolderStatus>(
                      valueListenable: _folder.status,
                      builder: (context, status, _) => switch (status) {
                        FolderStatus.loading => const Skeleton(label: 'Reading the pages'),
                        FolderStatus.failed => _Failed(folder: _folder),
                        FolderStatus.ready => _Body(
                          workspace: _workspace,
                          path: widget.path,
                          folder: _folder,
                          links: _links,
                        ),
                      },
                    ),
                  ),
                );
              },
            ),
          ),
        ],
      ),
    );
  }
}

// The open view's layout, or a word that the page has no sub-pages yet.
class _Body extends StatelessWidget {
  const _Body({
    required this.workspace,
    required this.path,
    required this.folder,
    required this.links,
  });

  final Workspace workspace;
  final String path;
  final FolderState folder;
  final FolderLinks links;

  @override
  Widget build(BuildContext context) => ValueSelector<List<FolderRow>, bool>(
    listenable: folder.rows,
    select: (rows) => rows.isEmpty && folder.total == 0,
    builder: (context, none, _) => none
        ? _Empty(workspace: workspace, path: path, links: links)
        : ValueSelector<SavedFolderView, PageMode>(
            listenable: folder.view,
            select: (view) => modeOf(view.layout),
            // A layout change crossfades, as the Tasks view's does.
            builder: (context, layout, _) => AnimatedSwitcher(
              duration: Motion.switchFor(context),
              switchInCurve: Motion.curve,
              switchOutCurve: Motion.curve,
              layoutBuilder: (current, previous) =>
                  Stack(fit: StackFit.expand, children: [...previous, ?current]),
              child: KeyedSubtree(
                key: ValueKey(layout),
                child: switch (layout) {
                  // Each of the board's columns has its own "New".
                  PageMode.kanban => FolderBoard(folder: folder, links: links),
                  // Each day has its own +, and the toolbar its New page.
                  PageMode.calendar => FolderCalendarView(
                    workspace: workspace,
                    folder: folder,
                    links: links,
                  ),
                  PageMode.gallery => _WithNew(
                    links: links,
                    child: FolderGallery(folder: folder, links: links, backend: workspace.backend),
                  ),
                  PageMode.list => _WithNew(
                    links: links,
                    child: FolderList(folder: folder, links: links),
                  ),
                  _ => _WithNew(
                    links: links,
                    child: FolderTable(folder: folder, links: links),
                  ),
                },
              ),
            ),
          ),
  );
}

// A view with "New" under it, fixed in place so it stays in reach however long the rows run.
class _WithNew extends StatelessWidget {
  const _WithNew({required this.links, required this.child});

  final FolderLinks links;
  final Widget child;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Expanded(child: child),
      NewPageButton(links: links),
    ],
  );
}

// Why a view shows less than it might: a views file read in part, a failed write or edit, or
// rows that couldn't be read again.
class _Notices extends StatelessWidget {
  const _Notices({required this.folder});

  final FolderState folder;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([
        folder.warnings,
        folder.failure,
        folder.readFailure,
        folder.status,
      ]),
      builder: (context, _) {
        final warnings = folder.warnings.value;
        final failure = folder.failure.value;
        // With no rows yet, it stands in their place.
        final unread = folder.status.value == FolderStatus.ready ? folder.readFailure.value : null;
        if (warnings.isEmpty && failure == null && unread == null) {
          return const SizedBox(height: Space.md);
        }
        return Padding(
          padding: const EdgeInsets.symmetric(vertical: Space.sm),
          child: Semantics(
            liveRegion: true,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (warnings.isNotEmpty)
                  Text(
                    'Part of the saved views file couldn’t be read, so it is shown as far as '
                    'it could be and left as it is until a view changes. ${warnings.join(' ')}',
                    style: TextStyle(fontSize: Font.small, color: palette.muted),
                  ),
                if (failure != null)
                  Text(
                    failure,
                    style: TextStyle(fontSize: Font.ui, color: palette.error),
                  ),
                if (unread != null) FailureRetry(unread, onRetry: folder.query),
              ],
            ),
          ),
        );
      },
    );
  }
}

// What the toolbar shows of the open view: how many filters and sorts, and its grouping.
typedef _Shape = (int, int, String?, PageMode);

class _Toolbar extends StatefulWidget {
  const _Toolbar({required this.workspace, required this.path, required this.folder});

  final Workspace workspace;
  final String path;
  final FolderState folder;

  @override
  State<_Toolbar> createState() => _ToolbarState();
}

class _ToolbarState extends State<_Toolbar> {
  final _search = TextEditingController();

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final folder = widget.folder;
    OutlineInputBorder border(Color colour, [double width = 1]) => OutlineInputBorder(
      borderRadius: BorderRadius.circular(Space.radius),
      borderSide: BorderSide(color: colour, width: width),
    );
    return ValueSelector<int?, bool>(
      listenable: folder.open,
      select: (open) => open != null,
      builder: (context, saved, _) => ValueSelector<SavedFolderView, _Shape>(
        listenable: folder.view,
        select: (view) => (view.filters.length, view.sorts.length, view.group, modeOf(view.layout)),
        builder: (context, shape, _) {
          final (filters, sorts, group, layout) = shape;
          return Wrap(
            spacing: Space.sm,
            runSpacing: Space.sm,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              // With saved views, each view's menu in the tabs sets its layout.
              // The six layouts scroll where the row is narrower than they are.
              if (!saved)
                ChoiceStrip<PageMode>(
                  label: 'Show the page as',
                  values: PageMode.values,
                  nameOf: pageViewName,
                  chosen: layout,
                  onChosen: (chosen) => widget.workspace.views.set(widget.path, chosen),
                  scrolls: true,
                ),
              SizedBox(
                width: 200,
                child: TextField(
                  controller: _search,
                  onChanged: folder.typed,
                  style: TextStyle(fontSize: Font.ui, color: palette.text),
                  decoration: InputDecoration(
                    isDense: true,
                    hintText: 'Search',
                    hintStyle: TextStyle(color: palette.faint),
                    prefixIcon: Icon(AppIcons.search, size: 16, color: palette.faint),
                    prefixIconConstraints: const BoxConstraints(minWidth: 32),
                    filled: true,
                    fillColor: palette.raised,
                    contentPadding: const EdgeInsets.symmetric(
                      horizontal: Space.md,
                      vertical: Space.sm,
                    ),
                    enabledBorder: border(palette.fieldLine),
                    focusedBorder: border(palette.focus, 2),
                  ),
                ),
              ),
              LabelButton(
                filters == 0 ? 'Filter' : 'Filter ($filters)',
                onPressed: () => showFilterEditor(context, folder),
              ),
              LabelButton(
                sorts == 0 ? 'Sort' : 'Sort ($sorts)',
                onPressed: () => showSortEditor(context, folder),
              ),
              // A calendar's chips show the title alone.
              if (layout != PageMode.calendar)
                LabelButton(
                  'Show properties',
                  onPressed: () => showPropertiesEditor(context, folder),
                ),
              if (layout == PageMode.kanban || layout == PageMode.list)
                _GroupBy(folder: folder, group: group, layout: layout),
              if (layout == PageMode.calendar) _PlaceBy(folder: folder),
            ],
          );
        },
      ),
    );
  }
}

class _GroupBy extends StatelessWidget {
  const _GroupBy({required this.folder, required this.group, required this.layout});

  final FolderState folder;
  final String? group;
  final PageMode layout;

  @override
  Widget build(BuildContext context) {
    // A board always groups, by status until another is chosen; a list may not.
    final shown = layout == PageMode.kanban ? group ?? 'status' : group;
    void choose(String? key) => folder.change(folder.view.value.copyWith(group: () => key));
    return Builder(
      builder: (anchor) => LabelButton(
        shown == null ? 'Group by' : 'Group by ${columnLabel(shown)}',
        onPressed: () => showMenuFrom(anchor, [
          if (layout == PageMode.list)
            MenuEntry('No grouping', () => choose(null), checked: shown == null),
          for (final key in groupKeys(folder.rows.value, folder.definitions.value))
            MenuEntry(columnLabel(key), () => choose(key), checked: key == shown),
        ]),
      ),
    );
  }
}

// Which date property puts the pages on the calendar; offered once pages have more than one.
class _PlaceBy extends StatelessWidget {
  const _PlaceBy({required this.folder});

  final FolderState folder;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([folder.rows, folder.view, folder.definitions]),
    builder: (context, _) {
      final defined = folder.definitions.value;
      final keys = dateKeys(folder.rows.value, defined);
      if (keys.length < 2) return const SizedBox.shrink();
      final shown = dateKeyOf(folder.rows.value, folder.view.value.date, defined);
      return Builder(
        builder: (anchor) => LabelButton(
          'Place by ${columnLabel(shown)}',
          onPressed: () => showMenuFrom(anchor, [
            for (final key in keys)
              MenuEntry(
                columnLabel(key),
                () => folder.change(folder.view.value.copyWith(date: () => key)),
                checked: key == shown,
              ),
          ]),
        ),
      );
    },
  );
}

class _Empty extends StatelessWidget {
  const _Empty({required this.workspace, required this.path, required this.links});

  final Workspace workspace;
  final String path;
  final FolderLinks links;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final add = links.addPage;
    return Align(
      alignment: Alignment.topLeft,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'No sub-pages yet. Their properties show here as rows and cards.',
            style: TextStyle(fontSize: Font.ui, color: palette.muted),
          ),
          const SizedBox(height: Space.sm),
          Wrap(
            spacing: Space.sm,
            runSpacing: Space.sm,
            children: [
              if (add != null)
                LabelButton('Add a page', tone: ButtonTone.primary, onPressed: () => add(const {})),
              LabelButton(
                'Show the document',
                onPressed: () => workspace.views.set(path, PageMode.document),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class _Failed extends StatelessWidget {
  const _Failed({required this.folder});

  final FolderState folder;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Align(
      alignment: Alignment.topLeft,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            folder.readFailure.value ?? '',
            style: TextStyle(fontSize: Font.ui, color: palette.error),
          ),
          const SizedBox(height: Space.sm),
          Pressable(
            onPressed: folder.load,
            child: Text('Try again', style: palette.linkWords(Font.ui)),
          ),
        ],
      ),
    );
  }
}
