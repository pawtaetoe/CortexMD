// A section's heading (docs/03 §4, Local + Server; docs/06): a caret folding the whole
// section, its name with a role or access badge, and New page and Bin for a section the user
// may change. A page dropped on it moves to the section's top level.
import 'package:flutter/material.dart';

import '../../rust/api/tree.dart';
import '../../state/page_paths.dart';
import '../../state/sidebar_state.dart';
import '../../state/workspace.dart';
import '../motion.dart';
import '../pressable.dart';
import '../tokens.dart';
import 'tree_row.dart';

// The group a section belongs to: Shared with me or Spaces.
class GroupHeading extends StatelessWidget {
  const GroupHeading(this.name, {super.key});

  final String name;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(Space.sm, Space.md, Space.sm, Space.xs),
      child: Semantics(
        header: true,
        child: Text(
          name,
          style: TextStyle(fontSize: Font.small, fontWeight: FontWeight.w600, color: palette.faint),
        ),
      ),
    );
  }
}

String? _badge(Section section) {
  if (section.archived) return 'Archived';
  return switch ((section.kind, section.badge)) {
    (SideKind.space, 'owner') => 'Owner',
    (SideKind.space, 'editor') => 'Editor',
    (SideKind.space, 'viewer') => 'Viewer',
    (SideKind.shared, 'view') => 'Can view',
    (SideKind.shared, 'comment') => 'Can comment',
    (SideKind.shared, 'edit') => 'Can edit',
    _ => null,
  };
}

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
    final binnable = section.writable && section.kind != SideKind.shared;
    return DragTarget<DraggedPage>(
      onWillAcceptWithDetails: (details) =>
          section.writable && canMoveTo(details.data.path, null, section.id),
      onAcceptWithDetails: (details) => workspace.movePage(details.data.path, side: section.id),
      builder: (context, candidates, _) => Container(
        margin: const EdgeInsets.only(top: Space.sm, bottom: Space.xs),
        decoration: BoxDecoration(
          color: candidates.isEmpty ? null : palette.hover,
          borderRadius: BorderRadius.circular(Space.radiusSm),
          border: Border.all(
            color: candidates.isEmpty ? palette.focus.withAlpha(0) : palette.focus,
          ),
        ),
        child: Row(
          children: [
            ValueListenableBuilder<bool>(
              valueListenable: sidebar.foldedOf(section.id),
              builder: (context, folded, _) => Pressable(
                onPressed: () => sidebar.toggleSection(section.id),
                label: folded ? 'Unfold $name' : 'Fold $name',
                padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 4),
                child: AnimatedRotation(
                  turns: folded ? 0 : 0.25,
                  duration: Motion.reduced(context) ? Duration.zero : Motion.colour,
                  curve: Motion.curve,
                  child: Icon(Icons.chevron_right, size: 14, color: palette.faint),
                ),
              ),
            ),
            Flexible(
              child: Semantics(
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
              ),
            ),
            if (badge != null) ...[const SizedBox(width: 6), _Badge(badge)],
            if (section.sharer != null) ...[
              const SizedBox(width: 6),
              Flexible(
                child: Text(
                  section.sharer!,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: Font.small, color: palette.faint),
                ),
              ),
            ],
            const Spacer(),
            if (section.writable && section.kind != SideKind.shared)
              Pressable(
                onPressed: () => workspace.newPage(section.id),
                label: 'New page in $name',
                padding: const EdgeInsets.all(4),
                child: Icon(Icons.add, size: 14, color: palette.muted),
              ),
            if (binnable)
              Pressable(
                onPressed: () => workspace.openBin(section.id),
                label: '$name Bin',
                padding: const EdgeInsets.all(4),
                child: Icon(Icons.delete_outline, size: 14, color: palette.muted),
              ),
          ],
        ),
      ),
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
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
      decoration: BoxDecoration(
        color: palette.codeFill,
        borderRadius: BorderRadius.circular(Space.radiusSm),
        border: Border.all(color: palette.border),
      ),
      child: Text(words, style: TextStyle(fontSize: 11, color: palette.muted)),
    );
  }
}
