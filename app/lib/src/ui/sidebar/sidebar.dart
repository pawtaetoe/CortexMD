// The sidebar (docs/03 §4 item 0): New page, the full-text search, the page trees (Server,
// Shared with me and Spaces above Local while a server is open, each folding on its own),
// and Settings at the foot, with the Bin there too when only Local shows.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderSliver;

import '../../rust/api/tree.dart';
import '../../state/page_actions.dart';
import '../../state/sidebar_state.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../motion.dart';
import '../page/page_menu.dart';
import '../popup.dart';
import '../pressable.dart';
import '../selector.dart';
import '../spaces/space_dialogs.dart';
import '../tokens.dart';
import '../vaults/vault_panel.dart';
import 'pinned_section.dart';
import 'search_results.dart';
import 'section_heading.dart';
import 'tree_row.dart';

class Sidebar extends StatelessWidget {
  const Sidebar({super.key, required this.workspace, required this.onOpen, this.phone = false});

  final Workspace workspace;
  // Opens a page, its title morphing from the row, or in a new tab as the click asked.
  final PageOpener onOpen;
  // On a phone the bottom bar has the Calendar, Tasks and Settings, and rows are taller.
  final bool phone;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final sidebar = workspace.sidebar;
    final current = workspace.tabs.current;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: phone ? 'Pages' : 'Sidebar',
      child: ColoredBox(
        color: palette.sidebar,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(Space.md, Space.lg, Space.md, Space.md),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _Header(
                vault: workspace.vaultName,
                // A phone's vault is the app's own folder; there is no other to open.
                onVault: phone ? null : () => showVaultPanel(context, workspace),
                onNewPage: () => workspace.newPage(),
              ),
              const SizedBox(height: Space.md),
              _SearchField(onChanged: sidebar.search),
              const SizedBox(height: Space.md),
              // The search's results take the trees' place while the box holds words.
              Expanded(
                child: ValueSelector<String, bool>(
                  listenable: sidebar.filter,
                  select: (query) => query.trim().isNotEmpty,
                  builder: (context, searching, _) => searching
                      ? SearchResultsList(
                          workspace: workspace,
                          onOpen: onOpen,
                          touch: phone,
                          skeleton: const _TreeSkeleton(),
                        )
                      : _Trees(workspace: workspace, onOpen: onOpen, touch: phone),
                ),
              ),
              Divider(height: Space.lg, thickness: 1, color: palette.border),
              _Foot(
                children: [
                  if (!phone) ...[
                    FootButton(
                      icon: Icons.calendar_month_outlined,
                      label: 'Calendar',
                      onPressed: workspace.openCalendar,
                      current: current,
                      shows: (target) => target is CalendarTarget,
                    ),
                    FootButton(
                      icon: Icons.check_circle_outline,
                      label: 'Tasks',
                      onPressed: workspace.openTasks,
                      current: current,
                      shows: (target) => target is TasksTarget,
                    ),
                  ],
                  // Shown only once Settings → Advanced connects a repository.
                  ValueListenableBuilder<bool>(
                    valueListenable: workspace.issues.connected,
                    builder: (context, connected, _) => !connected
                        ? const SizedBox.shrink()
                        : FootButton(
                            icon: Icons.adjust,
                            label: 'Issues',
                            onPressed: workspace.openIssues,
                            current: current,
                            shows: (target) => target is IssuesTarget,
                          ),
                  ),
                  // One Bin for every side; its view switches between them.
                  FootButton(
                    icon: Icons.delete_outline,
                    label: 'Bin',
                    onPressed: () => workspace.openBin(),
                    current: current,
                    shows: (target) => target is BinTarget,
                  ),
                  if (!phone)
                    FootButton(
                      icon: Icons.settings_outlined,
                      label: 'Settings',
                      onPressed: workspace.openSettings,
                      current: current,
                      shows: (target) => target is SettingsTarget,
                    ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}

// Share of the window's height the foot may take before it scrolls.
const _footShare = 0.4;

// The foot's buttons; in a short window with large text they scroll rather than overflow.
class _Foot extends StatelessWidget {
  const _Foot({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * _footShare),
    child: SingleChildScrollView(
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: children),
    ),
  );
}

class _Header extends StatelessWidget {
  const _Header({required this.vault, required this.onVault, required this.onNewPage});

  // The open vault's name; pressing it opens the vault switcher, where there is one.
  final String vault;
  final VoidCallback? onVault;
  final VoidCallback onNewPage;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final name = Text(
      vault,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(
        fontSize: Font.ui,
        fontWeight: FontWeight.w600,
        letterSpacing: -0.2,
        color: palette.text,
      ),
    );
    final onVault = this.onVault;
    final newPage = Pressable(
      onPressed: onNewPage,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(Icons.add, size: 16, color: palette.muted),
          const SizedBox(width: 4),
          Flexible(
            child: Text(
              'New page',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: Font.ui, color: palette.text),
            ),
          ),
        ],
      ),
    );
    return LayoutBuilder(
      builder: (context, constraints) => Row(
        children: [
          Expanded(
            child: Align(
              alignment: Alignment.centerLeft,
              child: onVault == null
                  ? Padding(
                      padding: const EdgeInsets.only(left: Space.sm),
                      child: name,
                    )
                  : Pressable(
                      onPressed: onVault,
                      label: 'Notes folder: $vault. Switch notes folder',
                      child: ExcludeSemantics(
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Flexible(child: name),
                            const SizedBox(width: 2),
                            Icon(Icons.unfold_more, size: 14, color: palette.muted),
                          ],
                        ),
                      ),
                    ),
            ),
          ),
          // At most half the row, so large text shortens it rather than overflowing.
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: constraints.maxWidth / 2),
            child: newPage,
          ),
        ],
      ),
    );
  }
}

class _SearchField extends StatelessWidget {
  const _SearchField({required this.onChanged});

  final ValueChanged<String> onChanged;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    OutlineInputBorder border(Color colour) => OutlineInputBorder(
      borderRadius: BorderRadius.circular(Space.radius),
      borderSide: BorderSide(color: colour),
    );
    // The hint is no name for a screen reader once words are typed, so the box has its own.
    return Semantics(
      textField: true,
      label: 'Search pages',
      child: TextField(
        onChanged: onChanged,
        style: TextStyle(fontSize: Font.ui, color: palette.text),
        decoration: InputDecoration(
          isDense: true,
          // Searches what pages say, not only their titles.
          hintText: 'Search pages',
          hintStyle: TextStyle(color: palette.faint),
          prefixIcon: Icon(Icons.search, size: 16, color: palette.faint),
          prefixIconConstraints: const BoxConstraints(minWidth: 32),
          filled: true,
          fillColor: palette.raised,
          contentPadding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.sm),
          enabledBorder: border(palette.fieldLine),
          focusedBorder: border(palette.focus),
        ),
      ),
    );
  }
}

// The sections in one lazy scrolling list; a group heading leads the shared pages and the
// spaces.
class _Trees extends StatelessWidget {
  const _Trees({required this.workspace, required this.onOpen, required this.touch});

  final Workspace workspace;
  final PageOpener onOpen;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final sidebar = workspace.sidebar;
    return ValueListenableBuilder<TreesStatus>(
      valueListenable: sidebar.status,
      builder: (context, status, _) => switch (status) {
        TreesStatus.loading => const _TreeSkeleton(),
        TreesStatus.failed => _TreeFailed(words: sidebar.failure, onRetry: workspace.refreshTrees),
        TreesStatus.ready => ValueListenableBuilder<List<Section>>(
          valueListenable: sidebar.sections,
          builder: (context, sections, _) {
            final serverOpen = sections.any((section) => section.kind == SideKind.server);
            final firstShared = sections.indexWhere((section) => section.kind == SideKind.shared);
            final firstSpace = sections.indexWhere((section) => section.kind == SideKind.space);
            final local = sections.indexWhere((section) => section.kind == SideKind.local);
            return CustomScrollView(
              slivers: [
                PinnedSection(workspace: workspace, onOpen: onOpen, touch: touch),
                for (final (at, section) in sections.indexed) ...[
                  if (at == firstShared)
                    const SliverToBoxAdapter(child: GroupHeading('Shared with me')),
                  if (at == firstSpace || (at == local && serverOpen && firstSpace < 0)) ...[
                    SliverToBoxAdapter(
                      child: GroupHeading(
                        'Spaces',
                        trailing: Builder(
                          builder: (button) => Pressable(
                            onPressed: () => showNewSpace(button, workspace),
                            label: 'New space',
                            padding: const EdgeInsets.all(Space.xs),
                            child: Icon(Icons.add, size: 14, color: Palette.of(context).muted),
                          ),
                        ),
                      ),
                    ),
                    if (firstSpace < 0) const SliverToBoxAdapter(child: _NoSpaces()),
                  ],
                  SliverToBoxAdapter(
                    child: sections.length > 1
                        ? SectionHeading(workspace: workspace, section: section)
                        : PagesHeading(workspace: workspace, section: section),
                  ),
                  SideSection(workspace: workspace, section: section, onOpen: onOpen, touch: touch),
                ],
                // With one side, the room below its pages takes a page back to the top level.
                if (sections.length == 1)
                  SliverFillRemaining(
                    hasScrollBody: false,
                    child: TopLevelDrop(
                      workspace: workspace,
                      section: sections.single,
                      builder: (context, over) => Container(
                        constraints: BoxConstraints(minHeight: rowExtentOf(context, touch: touch)),
                        decoration: BoxDecoration(
                          borderRadius: BorderRadius.circular(Space.radiusSm),
                          border: Border.all(
                            color: over
                                ? Palette.of(context).focus
                                : Palette.of(context).focus.withAlpha(0),
                          ),
                        ),
                      ),
                    ),
                  ),
              ],
            );
          },
        ),
      },
    );
  }
}

class _NoSpaces extends StatelessWidget {
  const _NoSpaces();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(Space.sm, 0, Space.sm, Space.sm),
      child: Text(
        'Spaces hold pages you work on with others.',
        style: TextStyle(fontSize: Font.small, color: palette.muted),
      ),
    );
  }
}

// A scroll that brings the open page's row into view, as long as the tab strip's.
const _reveal = Duration(milliseconds: 180);

// One section's rows; rebuilds when its own rows change, never for another section.
class SideSection extends StatefulWidget {
  const SideSection({
    super.key,
    required this.workspace,
    required this.section,
    required this.onOpen,
    this.touch = false,
  });

  final Workspace workspace;
  final Section section;
  final PageOpener onOpen;
  final bool touch;

  @override
  State<SideSection> createState() => _SideSectionState();
}

class _SideSectionState extends State<SideSection> {
  final _list = GlobalKey();
  // Every row's height as last built, which the scroll to the open row counts in.
  var _extent = 0.0;

  @override
  void initState() {
    super.initState();
    widget.workspace.tabs.currentPath.addListener(_showOpenRow);
    _showOpenRow();
  }

  @override
  void dispose() {
    widget.workspace.tabs.currentPath.removeListener(_showOpenRow);
    super.dispose();
  }

  // Once the tree has unfolded to the open page, scrolls the least that shows its row; focus
  // stays where it is.
  void _showOpenRow() {
    if (widget.workspace.tabs.currentPath.value == null) return;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => _scrollToOpenRow())
      ..ensureVisualUpdate();
  }

  void _scrollToOpenRow() {
    final path = widget.workspace.tabs.currentPath.value;
    final rows = widget.workspace.sidebar.rowsOf(widget.section.id).value;
    final index = rows.indexWhere((shown) => shown.row.path == path);
    final position = mounted ? Scrollable.maybeOf(context)?.position : null;
    if (_list.currentContext?.findRenderObject() case final RenderSliver sliver
        when index >= 0 && position != null) {
      _scrollTo(position, sliver.constraints.precedingScrollExtent, index);
    }
  }

  void _scrollTo(ScrollPosition position, double listTop, int index) {
    final top = listTop + index * _extent;
    final bottom = top + _extent - position.viewportDimension;
    final target = top < position.pixels ? top : (bottom > position.pixels ? bottom : null);
    if (target == null) return;
    final to = target.clamp(position.minScrollExtent, position.maxScrollExtent);
    Motion.reduced(context)
        ? position.jumpTo(to)
        : position.animateTo(to, duration: _reveal, curve: Motion.curve);
  }

  @override
  Widget build(BuildContext context) {
    final workspace = widget.workspace;
    final section = widget.section;
    final touch = widget.touch;
    final onOpen = widget.onOpen;
    final sidebar = workspace.sidebar;
    // Once per build of the list, not per row.
    final extent = _extent = rowExtentOf(context, touch: touch);
    return ValueListenableBuilder<List<VisibleRow>>(
      valueListenable: sidebar.rowsOf(section.id),
      builder: (context, rows, _) {
        if (rows.isEmpty) {
          if (sidebar.foldedOf(section.id).value) return const SliverToBoxAdapter();
          return SliverToBoxAdapter(
            child: _NoRows(
              onNewPage: section.writable ? () => workspace.newPage(section.id) : null,
            ),
          );
        }
        // Rows first built a while after the change (scrolled to) just show.
        final recent =
            DateTime.now().difference(sidebar.changedAt) < const Duration(milliseconds: 300);
        return SliverFixedExtentList(
          key: _list,
          itemExtent: extent,
          delegate: SliverChildBuilderDelegate(
            (context, index) {
              final shown = rows[index];
              return TreeRowTile(
                key: ValueKey(shown.row.key),
                touch: touch,
                shown: shown,
                generation: sidebar.generation,
                extent: extent,
                animate: recent,
                currentPath: workspace.tabs.currentPath,
                sharedMarks: workspace.sharedMarks,
                // Only spaces' pages have others editing them.
                editing: section.id.startsWith('space:') ? workspace.presence.editing : null,
                writable: section.writable,
                onOpen: onOpen,
                onToggle: sidebar.toggle,
                onDrop: (page, parent) => workspace.movePage(page, parent: parent),
                onMenu: (anchor, path, {at}) =>
                    showMenuFrom(anchor, pageMenu(anchor, workspace, path), at: at),
                onAddInside: workspace.newSubPage,
              );
            },
            childCount: rows.length,
            findChildIndexCallback: (key) {
              final at = rows.indexWhere((shown) => ValueKey(shown.row.key) == key);
              return at < 0 ? null : at;
            },
          ),
        );
      },
    );
  }
}

class _NoRows extends StatelessWidget {
  const _NoRows({required this.onNewPage});

  final VoidCallback? onNewPage;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final words = TextStyle(fontSize: Font.ui, color: palette.muted);
    return Padding(
      padding: const EdgeInsets.all(Space.sm),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('No pages yet.', style: words),
          if (onNewPage != null) ...[
            const SizedBox(height: Space.xs),
            Pressable(
              onPressed: onNewPage,
              child: Text(
                'Make the first page',
                style: TextStyle(fontSize: Font.ui, color: palette.link),
              ),
            ),
          ],
        ],
      ),
    );
  }
}

// Static bars where rows will be, with no pulse (docs/03 §4).
class _TreeSkeleton extends StatelessWidget {
  const _TreeSkeleton();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: 'Loading pages',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final width in const [0.7, 0.5, 0.8, 0.6, 0.45])
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 7),
              child: FractionallySizedBox(
                widthFactor: width,
                child: Container(
                  height: 14,
                  decoration: BoxDecoration(
                    color: palette.border,
                    borderRadius: BorderRadius.circular(4),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _TreeFailed extends StatelessWidget {
  const _TreeFailed({required this.words, required this.onRetry});

  final String words;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.all(Space.sm),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Couldn’t list your pages. $words',
            style: TextStyle(fontSize: Font.ui, color: palette.error),
          ),
          const SizedBox(height: Space.sm),
          Pressable(
            onPressed: onRetry,
            child: Text(
              'Try again',
              style: TextStyle(fontSize: Font.ui, color: palette.link),
            ),
          ),
        ],
      ),
    );
  }
}

// A view at the sidebar's foot, marked current while the active tab shows it (React's
// `aria-current="page"`). Only its own mark listens to the tab, so a switch rebuilds the
// two buttons whose mark moved.
class FootButton extends StatelessWidget {
  const FootButton({
    super.key,
    required this.icon,
    required this.label,
    required this.onPressed,
    required this.current,
    required this.shows,
  });

  final IconData icon;
  final String label;
  final VoidCallback onPressed;
  // What the active tab shows, and whether that is this button's view.
  final ValueListenable<TabTarget> current;
  final bool Function(TabTarget target) shows;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueSelector<TabTarget, bool>(
      listenable: current,
      select: shows,
      // Pressable reads it out as selected, the current place.
      builder: (context, open, _) => Pressable(
        onPressed: onPressed,
        selected: open,
        child: Row(
          children: [
            Icon(icon, size: 16, color: open ? palette.text : palette.muted),
            const SizedBox(width: Space.sm),
            Flexible(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: Font.ui,
                  color: palette.text,
                  fontWeight: open ? FontWeight.w500 : FontWeight.w400,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
