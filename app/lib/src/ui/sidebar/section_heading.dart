// A section's heading (docs/03 §4, Local + Server; docs/06): a caret folding the whole
// section, its name with a role or access badge, and New page for a section the user may
// change; the Bin sits in the sidebar's foot, so no icon here reads as deleting the section. A page dropped on it moves to the section's top level.
import 'package:flutter/material.dart';

import '../../rust/api/spaces.dart';
import '../../rust/api/tree.dart';
import '../../state/page_paths.dart';
import '../../state/sidebar_state.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../github/link_repos.dart';
import '../kit/app_icons.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../layout.dart';
import '../spaces/space_dialogs.dart';
import '../kit/tokens.dart';
import 'sync_mark.dart';
import 'tree_row.dart';

// The group a section belongs to: Shared with me or Spaces.
class GroupHeading extends StatelessWidget {
  const GroupHeading(this.name, {super.key, this.trailing});

  final String name;
  // Beside the name, such as New space.
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: EdgeInsets.fromLTRB(Space.sm, Space.md, 0, trailing == null ? Space.xs : 0),
      child: Row(
        children: [
          Expanded(
            child: Semantics(
              header: true,
              child: Text(
                name,
                style: TextStyle(
                  fontSize: Font.small,
                  fontWeight: FontWeight.w600,
                  color: palette.faint,
                ),
              ),
            ),
          ),
          ?trailing,
        ],
      ),
    );
  }
}

String? _badge(Section section) {
  if (section.archived) return 'Archived';
  return switch ((section.kind, section.badge)) {
    (SideKind.space, 'owner') => 'Owner',
    (SideKind.space, 'viewer') || (SideKind.shared, 'view') => 'Can view',
    (SideKind.shared, 'comment') => 'Can comment',
    (SideKind.space, 'editor') || (SideKind.shared, 'edit') => 'Can edit',
    _ => null,
  };
}

// The least ems of the name kept in sight, and those its badge and sharer take.
const _nameEms = 5.5;
const _marksEms = 5;

// Its buttons go under the name where the two don't fit side by side.
class SectionHeading extends StatelessWidget {
  const SectionHeading({super.key, required this.workspace, required this.section});

  final Workspace workspace;
  final Section section;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final sidebar = workspace.sidebar;
    final badge = _badge(section);
    final name = section.name;
    final fold = ValueListenableBuilder<bool>(
      valueListenable: sidebar.foldedOf(section.id),
      builder: (context, folded, _) => Pressable(
        onPressed: () => sidebar.toggleSection(section.id),
        label: folded ? 'Unfold $name' : 'Fold $name',
        padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.xs),
        child: AnimatedRotation(
          turns: folded ? 0 : 0.25,
          duration: Motion.reduced(context) ? Duration.zero : Motion.colour,
          curve: Motion.curve,
          child: Icon(AppIcons.collapsed, size: 14, color: palette.faint),
        ),
      ),
    );
    final marks = [
      if (badge != null) ...[const SizedBox(width: 6), Flexible(child: _Badge(badge))],
      if (section.sharer case final sharer?) ...[
        const SizedBox(width: 6),
        Flexible(
          child: Text(
            sharer,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(fontSize: Font.small, color: palette.muted),
          ),
        ),
      ],
    ];
    final buttons = [
      CollapseAllButton(sidebar: sidebar, section: section),
      if (_takesPages)
        Tooltip(
          message: 'New page',
          excludeFromSemantics: true,
          child: Pressable(
            onPressed: () => workspace.newPage(section.id),
            label: 'New page in $name',
            padding: const EdgeInsets.all(Space.xs),
            child: Icon(AppIcons.newPage, size: 14, color: palette.muted),
          ),
        ),
      if (section.kind == SideKind.space) _SpaceMenuButton(workspace: workspace, section: section),
      if (section.kind == SideKind.local) LocalMenuButton(workspace: workspace, section: section),
    ];
    return TopLevelDrop(
      workspace: workspace,
      section: section,
      builder: (context, over) => Container(
        margin: const EdgeInsets.only(top: Space.sm, bottom: Space.xs),
        decoration: BoxDecoration(
          color: over ? palette.hover : null,
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: over ? palette.focus : palette.focus.withAlpha(0)),
        ),
        child: LayoutBuilder(
          builder: (context, constraints) {
            final synced = section.kind == SideKind.server;
            final heading = Semantics(
              header: true,
              child: Text(
                name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: Font.small,
                  fontWeight: FontWeight.w600,
                  color: palette.muted,
                ),
              ),
            );
            final title = [
              fold,
              Flexible(
                // The sync mark and its words drop under the name when they don't fit.
                child: synced
                    ? Wrap(
                        spacing: 2,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        children: [
                          heading,
                          SyncMark(workspace: workspace),
                        ],
                      )
                    : heading,
              ),
            ];
            // The name and its marks take the room left, so the buttons sit at the right edge.
            // The sync mark's words count as marks, shown or not, so the buttons never move.
            final marked = synced || marks.isNotEmpty;
            if (_fitsOneLine(context, constraints.maxWidth, marked: marked)) {
              return Row(
                children: [
                  Expanded(child: Row(children: [...title, ...marks])),
                  ...buttons,
                ],
              );
            }
            return Column(
              children: [
                Row(children: title),
                Row(
                  children: [
                    Expanded(child: Row(children: marks)),
                    ...buttons,
                  ],
                ),
              ],
            );
          },
        ),
      ),
    );
  }

  bool get _takesPages => section.writable && section.kind != SideKind.shared;
  bool get _hasMenu => section.kind == SideKind.space || section.kind == SideKind.local;

  // Whether the start of the name shows with its marks and buttons beside it. Collapse all counts
  // while hidden, so unfolding a page never moves the heading.
  bool _fitsOneLine(BuildContext context, double width, {required bool marked}) {
    final buttons = 2 + (_takesPages ? 1 : 0) + (_hasMenu ? 1 : 0);
    final words = MediaQuery.textScalerOf(context).scale(Font.small);
    return width - buttons * minHit(context) >= words * (_nameEms + (marked ? _marksEms : 0));
  }
}

// Takes a page dropped on it to the top level of `section` (docs/03 §4); `over` while one
// it would take is held over it.
class TopLevelDrop extends StatelessWidget {
  const TopLevelDrop({
    super.key,
    required this.workspace,
    required this.section,
    required this.builder,
  });

  final Workspace workspace;
  final Section section;
  final Widget Function(BuildContext context, bool over) builder;

  @override
  Widget build(BuildContext context) {
    return DragTarget<DraggedPage>(
      onWillAcceptWithDetails: (details) =>
          section.writable && canMoveTo(details.data.path, null, section.id),
      onAcceptWithDetails: (details) => workspace.movePage(details.data.path, side: section.id),
      builder: (context, candidates, _) => builder(context, candidates.isNotEmpty),
    );
  }
}

// The lone side's heading, "Pages", with Collapse all; a page dropped on it goes to the top
// level, as on a side's heading when several show.
class PagesHeading extends StatelessWidget {
  const PagesHeading({super.key, required this.workspace, required this.section});

  final Workspace workspace;
  final Section section;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return TopLevelDrop(
      workspace: workspace,
      section: section,
      builder: (context, over) => Container(
        // Grows with larger text rather than cutting it.
        constraints: const BoxConstraints(minHeight: 26),
        alignment: Alignment.centerLeft,
        padding: const EdgeInsets.only(left: Space.sm),
        decoration: BoxDecoration(
          color: over ? palette.hover : null,
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: over ? palette.focus : palette.focus.withAlpha(0)),
        ),
        child: Row(
          children: [
            Expanded(
              child: Semantics(
                header: true,
                child: Text(
                  'Pages',
                  style: TextStyle(
                    fontSize: Font.small,
                    fontWeight: FontWeight.w600,
                    color: palette.muted,
                  ),
                ),
              ),
            ),
            CollapseAllButton(sidebar: workspace.sidebar, section: section),
            if (section.kind == SideKind.local)
              LocalMenuButton(workspace: workspace, section: section),
          ],
        ),
      ),
    );
  }
}

// Folds every page of the section at once; shown while any is unfolded. Only the caret
// turns, so folding stays instant (docs/03 §4).
class CollapseAllButton extends StatelessWidget {
  const CollapseAllButton({super.key, required this.sidebar, required this.section});

  final SidebarState sidebar;
  final Section section;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueSelector<List<VisibleRow>, bool>(
      listenable: sidebar.rowsOf(section.id),
      select: (rows) => rows.any((shown) => shown.expanded),
      builder: (context, unfolded, _) => unfolded
          ? Tooltip(
              message: 'Collapse all',
              excludeFromSemantics: true,
              child: Pressable(
                onPressed: () => sidebar.collapseAll(section.id),
                label: sidebar.sections.value.length < 2
                    ? 'Collapse all pages'
                    : 'Collapse all pages in ${section.name}',
                padding: const EdgeInsets.all(Space.xs),
                child: Icon(AppIcons.collapse, size: 14, color: palette.muted),
              ),
            )
          : const SizedBox.shrink(),
    );
  }
}

// A space's ⋯ menu, once the server has listed the space.
class _SpaceMenuButton extends StatelessWidget {
  const _SpaceMenuButton({required this.workspace, required this.section});

  final Workspace workspace;
  final Section section;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<List<SpaceInfo>>(
      valueListenable: workspace.spaces,
      builder: (context, _, _) {
        final space = workspace.spaceOf(section.id);
        if (space == null) return const SizedBox.shrink();
        return Pressable(
          onPressed: () => showMenuFrom(context, spaceMenu(context, workspace, space)),
          label: '${section.name} menu',
          padding: const EdgeInsets.all(Space.xs),
          child: Icon(AppIcons.more, size: 14, color: palette.muted),
        );
      },
    );
  }
}

// Local's ⋯ menu: the repositories its GitHub group brings in, kept on this device.
class LocalMenuButton extends StatelessWidget {
  const LocalMenuButton({super.key, required this.workspace, required this.section});

  final Workspace workspace;
  final Section section;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: () => showMenuFrom(context, linkMenuEntries(context, workspace, localSection)),
      label: '${section.name} menu',
      padding: const EdgeInsets.all(Space.xs),
      child: Icon(AppIcons.more, size: 14, color: palette.muted),
    );
  }
}

class _Badge extends StatelessWidget {
  const _Badge(this.words);

  final String words;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: Space.tight, vertical: 1),
      decoration: BoxDecoration(
        color: palette.codeFill,
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Text(
        words,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(fontSize: Font.small, color: palette.muted),
      ),
    );
  }
}
