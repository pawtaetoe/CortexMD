// One sidebar row: its icon and title, and a caret at the end for a page with sub-pages. Only its mark
// listens to the open page, so a page switch rebuilds the two rows whose mark moved. A page
// drags onto another to move inside it; rows that moved slide to their places (FLIP). A page's
// row opens its page menu from its ⋯, a right-click or, on touch, a long press.
import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../../rust/api/sharing.dart';
import '../../state/page_paths.dart';
import '../../state/sidebar_state.dart';
import '../../state/tabs_state.dart';
import '../kit/app_icons.dart';
import '../kit/cut_text.dart';
import '../kit/flip.dart';
import '../kit/focus_area.dart';
import '../kit/held_draggable.dart';
import '../keys.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../presence_marks.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../title_morph.dart';
import '../kit/tokens.dart';
import 'agent_count.dart';

part 'page_row.dart';
part 'row_drag.dart';

const _indent = 18.0;
// As wide as the smallest hit area, so the caret is easy to hit.
const _caretWidth = minHitDesktop;
// A row's room above and below its text, and the text's line as a share of its size.
const _rowPad = Space.sm;
const _rowLine = 1.1;
// The least a row takes on a computer.
const _rowMin = 32.0;

// Every row's height, so the list lays out lazily: a line of the reader's text size with
// room around it, never under 32 px, and a finger's on a phone. Asked once per list.
double rowExtentOf(BuildContext context, {required bool touch}) {
  final text = MediaQuery.textScalerOf(context).scale(Font.ui);
  return math.max(touch ? touchTarget : _rowMin, text * _rowLine + 2 * _rowPad);
}

// Opens the page menu of the page at `path` from `anchor`, or at the window point `at`.
typedef RowMenu = Future<void> Function(BuildContext anchor, String path, {Offset? at});

class TreeRowTile extends StatelessWidget {
  const TreeRowTile({
    super.key,
    required this.shown,
    required this.generation,
    required this.extent,
    required this.animate,
    required this.currentPath,
    required this.sharedMarks,
    required this.writable,
    required this.onOpen,
    required this.onToggle,
    required this.onDrop,
    required this.onMenu,
    required this.onAddInside,
    this.touch = false,
    this.editing,
  });

  final VisibleRow shown;
  // Who else is editing which page; only a space's rows have it.
  final Editing? editing;
  final int generation;
  // The row's height, which a slide from another place is measured in.
  final double extent;
  // On touch: taller rows, and the buttons always show.
  final bool touch;
  // Whether the row's slide or fade from the last change still plays.
  final bool animate;
  final ValueListenable<String?> currentPath;
  final ValueListenable<Map<String, SharedMark>> sharedMarks;
  // Whether its section takes moves.
  final bool writable;
  final PageOpener onOpen;
  final void Function(String key) onToggle;
  final void Function(String page, String parent) onDrop;
  final RowMenu onMenu;
  final void Function(String parent) onAddInside;

  @override
  Widget build(BuildContext context) {
    final row = shown.row;
    final path = row.path;
    final hasChildren = row.descendants > 0;
    final caret = SizedBox(
      width: touch ? touchTarget : _caretWidth,
      child: hasChildren
          ? _Caret(
              touch: touch,
              expanded: shown.expanded,
              title: row.title,
              onTap: () => onToggle(row.key),
            )
          : null,
    );
    final body = ValueSelector<String?, bool>(
      listenable: currentPath,
      select: (current) => path != null && current == path,
      builder: (context, open, mark) => RowBody(
        shown: shown,
        open: open,
        mark: mark,
        onPressed: path == null
            ? () => onToggle(row.key)
            : () => onOpen(path, row.title, clickIntent()),
        onMiddleClick: path == null
            ? null
            : () => onOpen(path, row.title, clickIntent(middle: true)),
      ),
      child: path == null
          ? null
          : Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                ValueSelector<Map<String, SharedMark>, SharedMark?>(
                  listenable: sharedMarks,
                  select: (marks) => marks[path],
                  builder: (context, mark, _) => SharedMarkIcon(mark: mark),
                ),
                if (editing != null) EditorsDotFor(editing: editing!, path: path),
              ],
            ),
    );
    final padding = EdgeInsetsDirectional.only(start: shown.depth * _indent);
    // A touch row takes a tap anywhere in its height.
    final align = touch ? CrossAxisAlignment.stretch : CrossAxisAlignment.center;
    return FlipSlide(
      generation: generation,
      from: animate ? Offset(0, shown.slide * extent) : Offset.zero,
      fadeIn: animate && shown.fresh,
      child: path == null
          ? Padding(
              padding: padding,
              child: Row(
                crossAxisAlignment: align,
                children: [
                  Expanded(child: body),
                  caret,
                ],
              ),
            )
          : PageRow(
              path: path,
              title: row.title,
              touch: touch,
              writable: writable,
              onMenu: onMenu,
              onAddInside: onAddInside,
              currentPath: currentPath,
              builder: (withActions, menu) => withActions(
                Padding(
                  padding: padding,
                  child: writable
                      ? _Dragging(
                          path: path,
                          title: row.title,
                          onDrop: onDrop,
                          onHeld: menu,
                          // A folded page unfolds once a drag rests on it.
                          onRest: hasChildren && !shown.expanded ? () => onToggle(row.key) : null,
                          child: body,
                        )
                      : body,
                ),
                end: caret,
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
    this.onMiddleClick,
    this.mark,
  });

  final VisibleRow shown;
  final bool open;
  final VoidCallback onPressed;
  // Opens the page in a new tab behind; none for a folder.
  final VoidCallback? onMiddleClick;
  // Its shared mark, which listens on its own.
  final Widget? mark;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final row = shown.row;
    final folder = row.path == null;
    final title = CutText(
      row.title,
      style: TextStyle(
        fontSize: Font.ui,
        color: open ? palette.text : palette.muted,
        fontWeight: open ? FontWeight.w600 : FontWeight.w400,
      ),
    );
    final icon = row.icon;
    // The row's own fill says which is open; a folder, which has none, lights up here.
    return Semantics(
      selected: open,
      child: Pressable(
        onPressed: onPressed,
        onMiddleClick: onMiddleClick,
        hoverFill: folder ? null : Palette.clear,
        padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.xs),
        child: Row(
          children: [
            Expanded(
              child: Row(
                children: [
                  if (!folder) ...[
                    RowIcon(icon, plain: AppIcons.page),
                    const SizedBox(width: Space.sm),
                  ],
                  Flexible(
                    child: folder
                        ? title
                        : MorphSource(path: row.path!, fontSize: Font.ui, child: title),
                  ),
                  if (row.conflict != null) const _ConflictMark(),
                  ?mark,
                ],
              ),
            ),
            AgentCount(row.agentThreads),
          ],
        ),
      ),
    );
  }
}

// A row's emoji, or its plain icon.
class RowIcon extends StatelessWidget {
  const RowIcon(this.emoji, {super.key, required this.plain});

  final String? emoji;
  final IconData plain;

  static const _size = 18.0;

  @override
  Widget build(BuildContext context) => SizedBox(
    width: MediaQuery.textScalerOf(context).scale(_size),
    child: emoji == null
        ? Icon(plain, size: _size, color: Palette.of(context).faint)
        : Text(
            emoji!,
            textAlign: TextAlign.center,
            softWrap: false,
            overflow: TextOverflow.visible,
            style: const TextStyle(fontSize: 14),
          ),
  );
}

// A conflict copy: edits kept apart when they overlapped with changes made elsewhere.
class _ConflictMark extends StatelessWidget {
  const _ConflictMark();

  @override
  Widget build(BuildContext context) {
    const words = 'Conflict copy';
    return Padding(
      padding: const EdgeInsets.only(left: Space.tight),
      child: Tooltip(
        message: words,
        child: Icon(
          AppIcons.conflictCopy,
          size: 13,
          color: Palette.of(context).attention,
          semanticLabel: words,
        ),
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
      padding: const EdgeInsets.only(left: Space.tight),
      child: Tooltip(
        message: words,
        child: Icon(
          byLink ? AppIcons.publicLink : AppIcons.shared,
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

  // Its whole cell takes the tap on touch.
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
        child: Icon(AppIcons.collapsed, size: touch ? 18 : 14, color: palette.faint),
      ),
    );
  }
}
