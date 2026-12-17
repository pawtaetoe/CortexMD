// A New tab's page (docs/03 §4 item 10): a search box that opens the palette, New page,
// and the pages opened lately with their icons and where each lives. ↑/↓ step
// through them, Enter opens one, and Ctrl (⌘) or a middle-click opens it in a new tab.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../state/recents.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../keys.dart';
import '../kit/pressable.dart';
import '../page/new_page_menu.dart';
import '../title_morph.dart';
import '../kit/tokens.dart';
import 'simple_views.dart';

// Recent pages listed, as many as the palette keeps.
const _shown = 8;

class NewTabView extends StatelessWidget {
  const NewTabView({super.key, required this.workspace, required this.onOpen});

  final Workspace workspace;
  final PageOpener onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    // No page title: a search box leads, so the view doesn't read as a note to type in.
    return ViewColumn(
      children: [
        _SearchBox(onPressed: workspace.palette.show),
        const SizedBox(height: Space.lg),
        Align(
          alignment: Alignment.centerLeft,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: Pressable(
                  onPressed: () => workspace.newPage(),
                  padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.sm),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Icon(Icons.add, size: 18, color: palette.muted),
                      const SizedBox(width: Space.sm),
                      Flexible(
                        child: Text(
                          'New page',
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
              NewPageMenuButton(workspace: workspace),
            ],
          ),
        ),
        const SizedBox(height: Space.xl),
        RecentList(workspace: workspace, onOpen: onOpen),
      ],
    );
  }
}

// The recent pages; rebuilds when they or the trees change, never with the rest.
class RecentList extends StatelessWidget {
  const RecentList({super.key, required this.workspace, required this.onOpen});

  final Workspace workspace;
  final PageOpener onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final sidebar = workspace.sidebar;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Semantics(
            header: true,
            child: Text(
              'Recent',
              style: TextStyle(
                fontSize: Font.small,
                fontWeight: FontWeight.w600,
                color: palette.muted,
              ),
            ),
          ),
          const SizedBox(height: Space.sm),
          ListenableBuilder(
            listenable: Listenable.merge([workspace.recents.listenable, sidebar.treesShown]),
            builder: (context, _) {
              // Pages another app removed since drop out once the trees say so.
              final pages = [
                for (final page in workspace.recents.pages)
                  if (sidebar.titleOf(page.path) != null) page,
              ].take(_shown).toList();
              if (pages.isEmpty) {
                return Text('Pages you open show here.', style: viewWords(palette));
              }
              // ↑ and ↓ move between the pages, as Tab and Shift+Tab do.
              return Shortcuts(
                shortcuts: const {
                  SingleActivator(LogicalKeyboardKey.arrowDown): NextFocusIntent(),
                  SingleActivator(LogicalKeyboardKey.arrowUp): PreviousFocusIntent(),
                },
                child: FocusTraversalGroup(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      for (final page in pages)
                        RecentRow(
                          key: ValueKey(page.path),
                          page: page,
                          title: sidebar.titleOf(page.path) ?? page.title,
                          icon: sidebar.iconOf(page.path),
                          place: sidebar.placeOf(page.path),
                          onOpen: onOpen,
                        ),
                    ],
                  ),
                ),
              );
            },
          ),
        ],
      ),
    );
  }
}

// One recent page; public so render-scope tests can count its rebuilds.
class RecentRow extends StatelessWidget {
  const RecentRow({
    super.key,
    required this.page,
    required this.title,
    required this.icon,
    required this.place,
    required this.onOpen,
  });

  final RecentPage page;
  final String title;
  final String? icon;
  // Where it lives ("Local / Projects"); empty at a lone side's top level.
  final String place;
  final PageOpener onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = title.isEmpty ? 'Untitled' : title;
    return Pressable(
      onPressed: () => onOpen(page.path, shown, clickIntent()),
      onMiddleClick: () => onOpen(page.path, shown, clickIntent(middle: true)),
      padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 7),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.baseline,
        textBaseline: TextBaseline.alphabetic,
        children: [
          SizedBox(
            width: 22,
            child: icon != null
                ? Text(icon!, style: const TextStyle(fontSize: 14))
                : Icon(Icons.description_outlined, size: 15, color: palette.muted),
          ),
          const SizedBox(width: Space.xs),
          Flexible(
            child: MorphSource(
              path: page.path,
              fontSize: Font.ui,
              child: Text(
                shown,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: Font.ui,
                  fontWeight: FontWeight.w500,
                  color: palette.text,
                ),
              ),
            ),
          ),
          if (place.isNotEmpty) ...[
            const SizedBox(width: Space.sm),
            // Capped, so a deep place never squeezes the title out.
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 280),
              child: Text(
                place,
                semanticsLabel: ', in $place',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
            ),
          ],
        ],
      ),
    );
  }
}

// Looks like the sidebar's search field; a click opens the palette's page search.
class _SearchBox extends StatelessWidget {
  const _SearchBox({required this.onPressed});

  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: onPressed,
      label: 'Search pages',
      fill: palette.raised,
      radius: Space.radius,
      padding: EdgeInsets.zero,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.md),
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: palette.fieldLine),
        ),
        child: Row(
          children: [
            Icon(Icons.search, size: 18, color: palette.faint),
            const SizedBox(width: Space.sm),
            Expanded(
              child: Text(
                'Search pages',
                style: TextStyle(fontSize: Font.body, color: palette.faint),
              ),
            ),
            ExcludeSemantics(child: _Key(keyLabel('K'))),
          ],
        ),
      ),
    );
  }
}

// A shortcut drawn as a key cap.
class _Key extends StatelessWidget {
  const _Key(this.label);

  final String label;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(4),
        border: Border.all(color: palette.quoteRail),
      ),
      child: Text(
        label,
        style: TextStyle(fontSize: Font.small, color: palette.muted),
      ),
    );
  }
}
