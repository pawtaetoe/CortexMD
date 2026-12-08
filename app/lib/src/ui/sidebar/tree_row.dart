// One sidebar row: a caret for a page with sub-pages, its icon and title. Only its mark
// listens to the open page, so a page switch rebuilds the two rows whose mark moved. A page
// drags onto another to move inside it; rows that moved slide to their places (FLIP).
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../rust/api/sharing.dart';
import '../../state/page_paths.dart';
import '../../state/sidebar_state.dart';
import '../flip.dart';
import '../layout.dart';
import '../motion.dart';
import '../pressable.dart';
import '../selector.dart';
import '../title_morph.dart';
import '../tokens.dart';

const _indent = 14.0;
const _caretWidth = 20.0;
// Every row's height, so the list lays out lazily; taller on a phone, for fingers.
const rowExtent = 32.0;
const touchRowExtent = touchTarget;

// A page being dragged in the sidebar.
@immutable
class DraggedPage {
  const DraggedPage(this.path);

  final String path;
}

class TreeRowTile extends StatelessWidget {
  const TreeRowTile({
    super.key,
    required this.shown,
    required this.generation,
    required this.animate,
    required this.currentPath,
    required this.sharedMarks,
    required this.writable,
    required this.onOpen,
    required this.onToggle,
    required this.onDrop,
    this.touch = false,
  });

  final VisibleRow shown;
  final int generation;
  // On a phone: taller rows, and a drag starts with a long press so a swipe scrolls.
  final bool touch;
  // Whether the row's slide or fade from the last change still plays.
  final bool animate;
  final ValueListenable<String?> currentPath;
  final ValueListenable<Map<String, SharedMark>> sharedMarks;
  // Whether its section takes moves.
  final bool writable;
  final void Function(String path, String title) onOpen;
  final void Function(String key) onToggle;
  final void Function(String page, String parent) onDrop;

  @override
  Widget build(BuildContext context) {
    final row = shown.row;
    final path = row.path;
    final hasChildren = row.descendants > 0 && shown.parentTitle == null;
    Widget body = ValueSelector<String?, bool>(
      listenable: currentPath,
      select: (current) => path != null && current == path,
      builder: (context, open, mark) => RowBody(
        shown: shown,
        open: open,
        mark: mark,
        onPressed: path == null ? () => onToggle(row.key) : () => onOpen(path, row.title),
      ),
      child: path == null
          ? null
          : ValueSelector<Map<String, SharedMark>, SharedMark?>(
              listenable: sharedMarks,
              select: (marks) => marks[path],
              builder: (context, mark, _) => SharedMarkIcon(mark: mark),
            ),
    );
    if (path != null && writable) {
      body = _Dragging(path: path, title: row.title, onDrop: onDrop, touch: touch, child: body);
    }
    return FlipSlide(
      generation: generation,
      from: animate ? Offset(0, shown.slide * (touch ? touchRowExtent : rowExtent)) : Offset.zero,
      fadeIn: animate && shown.fresh,
      child: Padding(
        padding: EdgeInsets.only(left: shown.depth * _indent),
        child: Row(
          // A phone's row takes a tap anywhere in its height.
          crossAxisAlignment: touch ? CrossAxisAlignment.stretch : CrossAxisAlignment.center,
          children: [
            SizedBox(
              width: touch ? touchTarget - Space.sm : _caretWidth,
              child: hasChildren
                  ? _Caret(
                      touch: touch,
                      expanded: shown.expanded,
                      title: row.title,
                      onTap: () => onToggle(row.key),
                    )
                  : null,
            ),
            Expanded(child: body),
          ],
        ),
      ),
    );
  }
}

// Drags the row's page, and takes another page dropped on it inside.
class _Dragging extends StatelessWidget {
  const _Dragging({
    required this.path,
    required this.title,
    required this.onDrop,
    required this.touch,
    required this.child,
  });

  final String path;
  final String title;
  final void Function(String page, String parent) onDrop;
  final bool touch;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return DragTarget<DraggedPage>(
      onWillAcceptWithDetails: (details) => canMoveTo(details.data.path, path),
      onAcceptWithDetails: (details) => onDrop(details.data.path, path),
      builder: (context, candidates, _) => DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(Space.radiusSm),
          border: Border.all(
            color: candidates.isEmpty ? palette.focus.withAlpha(0) : palette.focus,
            width: 2,
          ),
        ),
        child: touch
            ? LongPressDraggable<DraggedPage>(
                data: DraggedPage(path),
                dragAnchorStrategy: pointerDragAnchorStrategy,
                feedback: _DragFeedback(title: title),
                childWhenDragging: Opacity(opacity: 0.4, child: child),
                child: child,
              )
            : Draggable<DraggedPage>(
                data: DraggedPage(path),
                dragAnchorStrategy: pointerDragAnchorStrategy,
                feedback: _DragFeedback(title: title),
                childWhenDragging: Opacity(opacity: 0.4, child: child),
                child: child,
              ),
      ),
    );
  }
}

class _DragFeedback extends StatelessWidget {
  const _DragFeedback({required this.title});

  final String title;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Transform.translate(
      offset: const Offset(12, 4),
      child: Container(
        constraints: const BoxConstraints(maxWidth: 240),
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
        decoration: BoxDecoration(
          color: palette.raised,
          borderRadius: BorderRadius.circular(Space.radiusSm),
          border: Border.all(color: palette.border),
          boxShadow: const [
            BoxShadow(color: Color(0x221C1917), blurRadius: 12, offset: Offset(0, 4)),
          ],
        ),
        child: Text(
          title,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
            fontFamily: Font.family,
            fontSize: Font.ui,
            color: palette.text,
            decoration: TextDecoration.none,
          ),
        ),
      ),
    );
  }
}

// The row's pressable part; public so render-scope tests can count its rebuilds.
class RowBody extends StatelessWidget {
  const RowBody({
    super.key,
    required this.shown,
    required this.open,
    required this.onPressed,
    this.mark,
  });

  final VisibleRow shown;
  final bool open;
  final VoidCallback onPressed;
  // Its shared mark, which listens on its own.
  final Widget? mark;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final row = shown.row;
    final folder = row.path == null;
    final parent = shown.parentTitle;
    final title = Text(
      row.title,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(
        fontSize: Font.ui,
        color: folder ? palette.muted : palette.text,
        fontWeight: open ? FontWeight.w500 : FontWeight.w400,
      ),
    );
    return Pressable(
      onPressed: onPressed,
      selected: open,
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
      child: Row(
        children: [
          if (row.icon != null) ...[
            Text(row.icon!, style: const TextStyle(fontSize: 13)),
            const SizedBox(width: 6),
          ],
          Flexible(
            child: folder ? title : MorphSource(path: row.path!, fontSize: Font.ui, child: title),
          ),
          if (parent != null) ...[
            const SizedBox(width: 6),
            Flexible(
              child: Text(
                parent,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
            ),
          ],
          ?mark,
        ],
      ),
    );
  }
}

// A page shared with people shows a people mark; one shared by link, a globe.
class SharedMarkIcon extends StatelessWidget {
  const SharedMarkIcon({super.key, required this.mark});

  final SharedMark? mark;

  @override
  Widget build(BuildContext context) {
    final mark = this.mark;
    if (mark == null || (mark.people == 0 && mark.links == 0)) return const SizedBox.shrink();
    final byLink = mark.links > 0;
    final words = [
      if (mark.people > 0)
        mark.people == 1 ? 'Shared with 1 person' : 'Shared with ${mark.people} people',
      if (byLink) 'Shared by link',
    ].join(', ');
    return Padding(
      padding: const EdgeInsets.only(left: 6),
      child: Tooltip(
        message: words,
        child: Icon(
          byLink ? Icons.public : Icons.people_outline,
          size: 13,
          color: Palette.of(context).faint,
          semanticLabel: words,
        ),
      ),
    );
  }
}

// Folding is instant; only the caret turns (docs/03 §4).
class _Caret extends StatelessWidget {
  const _Caret({
    required this.touch,
    required this.expanded,
    required this.title,
    required this.onTap,
  });

  // Its whole cell takes the tap on a phone.
  final bool touch;
  final bool expanded;
  final String title;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: onTap,
      label: expanded ? 'Fold $title' : 'Unfold $title',
      padding: EdgeInsets.all(touch ? 9 : 1),
      child: AnimatedRotation(
        turns: expanded ? 0.25 : 0,
        duration: Motion.reduced(context) ? Duration.zero : Motion.colour,
        curve: Motion.curve,
        child: Icon(Icons.chevron_right, size: touch ? 18 : 14, color: palette.faint),
      ),
    );
  }
}
