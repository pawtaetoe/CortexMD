// One sidebar row: a caret for a page with sub-pages, its icon and title. Only its mark
// listens to the open page, so a page switch rebuilds the two rows whose mark moved. A page
// drags onto another to move inside it; rows that moved slide to their places (FLIP). A page's
// row opens its page menu from its ⋯, a right-click or, on a phone, a long press.
import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../rust/api/sharing.dart';
import '../../state/page_paths.dart';
import '../../state/sidebar_state.dart';
import '../../state/tabs_state.dart';
import '../kit/flip.dart';
import '../keys.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../presence_marks.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../title_morph.dart';
import '../kit/tokens.dart';

const _indent = 14.0;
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

// A page being dragged in the sidebar.
@immutable
class DraggedPage {
  const DraggedPage(this.path);

  final String path;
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
  // On a phone: taller rows, and a drag starts with a long press so a swipe scrolls.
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
    final padding = EdgeInsets.only(left: shown.depth * _indent);
    // A phone's row takes a tap anywhere in its height.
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
                  caret,
                  Expanded(child: body),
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
              builder: (withActions, menu) => Padding(
                padding: padding,
                child: Row(
                  crossAxisAlignment: align,
                  children: [
                    caret,
                    Expanded(
                      child: withActions(
                        writable
                            ? _Dragging(
                                path: path,
                                title: row.title,
                                onDrop: onDrop,
                                touch: touch,
                                onHeld: menu,
                                // A folded page unfolds once a drag rests on it.
                                onRest: hasChildren && !shown.expanded
                                    ? () => onToggle(row.key)
                                    : null,
                                child: body,
                              )
                            : body,
                      ),
                    ),
                  ],
                ),
              ),
            ),
    );
  }
}

// A page's row with its ⋯ (and, on desktop, "+" to add a page inside), shown while the
// pointer is over the row or the keyboard is on them, always on a phone. A right-click, the
// Menu key or Shift+F10 opens the page menu too; on a phone a long press does. The row stays
// lit while its menu is open. Hovering or the menu rebuilds no `RowBody`. Pinned rows use it
// too.
class PageRow extends StatefulWidget {
  const PageRow({
    super.key,
    required this.path,
    required this.title,
    required this.touch,
    required this.writable,
    required this.onMenu,
    required this.onAddInside,
    required this.builder,
  });

  final String path;
  final String title;
  final bool touch;
  final bool writable;
  final RowMenu onMenu;
  final void Function(String parent) onAddInside;
  // The row, given a wrapper adding the buttons after its title and the menu opener a
  // long press calls.
  final Widget Function(
    Widget Function(Widget main) withActions,
    void Function(BuildContext anchor) menu,
  )
  builder;

  @override
  State<PageRow> createState() => _PageRowState();
}

class _PageRowState extends State<PageRow> {
  // Whether the buttons show: the pointer is over the row or its menu is open.
  final _hovered = ValueNotifier<bool>(false);
  final _menuOpen = ValueNotifier<bool>(false);
  var _pointerIn = false;

  @override
  void dispose() {
    _hovered.dispose();
    _menuOpen.dispose();
    super.dispose();
  }

  void _hover(bool pointerIn) {
    _pointerIn = pointerIn;
    _hovered.value = _pointerIn || _menuOpen.value;
  }

  Future<void> _open(BuildContext anchor, {Offset? at}) async {
    _menuOpen.value = true;
    _hover(_pointerIn);
    try {
      await widget.onMenu(anchor, widget.path, at: at);
    } finally {
      if (mounted) {
        _menuOpen.value = false;
        _hover(_pointerIn);
      }
    }
  }

  void _menu({Offset? at}) => _open(context, at: at);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final actions = _RowActions(
      title: widget.title,
      shown: widget.touch ? null : _hovered,
      onMenu: _open,
      onAddInside: widget.writable && !widget.touch ? () => widget.onAddInside(widget.path) : null,
    );
    // The title and buttons, lit like a hovered row while the menu is open.
    Widget withActions(Widget main) => ValueListenableBuilder<bool>(
      valueListenable: _menuOpen,
      child: Row(
        crossAxisAlignment: widget.touch ? CrossAxisAlignment.stretch : CrossAxisAlignment.center,
        children: [
          Expanded(child: main),
          actions,
        ],
      ),
      builder: (context, open, child) => DecoratedBox(
        decoration: BoxDecoration(
          color: open ? palette.hover : null,
          borderRadius: BorderRadius.circular(Space.radiusSm),
        ),
        child: child,
      ),
    );
    Widget row = widget.builder(withActions, _open);
    // A row its section can't drag still opens its menu on a long press (the Options button
    // is the visible way).
    if (widget.touch && !widget.writable) {
      row = GestureDetector(onLongPress: _menu, child: row);
    }
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.contextMenu): _menu,
        const SingleActivator(LogicalKeyboardKey.f10, shift: true): _menu,
      },
      child: MouseRegion(
        onEnter: (_) => _hover(true),
        onExit: (_) => _hover(false),
        // Only a right click; the keys above and the row's Options button do the same.
        child: GestureDetector(
          onSecondaryTapUp: (details) => _menu(at: details.globalPosition),
          child: row,
        ),
      ),
    );
  }
}

class _RowActions extends StatefulWidget {
  const _RowActions({
    required this.title,
    required this.shown,
    required this.onMenu,
    required this.onAddInside,
  });

  final String title;
  // Whether the pointer is over the row; null on a phone, where they always show.
  final ValueListenable<bool>? shown;
  final void Function(BuildContext anchor) onMenu;
  final VoidCallback? onAddInside;

  @override
  State<_RowActions> createState() => _RowActionsState();
}

class _RowActionsState extends State<_RowActions> {
  final _focused = ValueNotifier<bool>(false);

  @override
  void dispose() {
    _focused.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final touch = widget.shown == null;
    final buttons = Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onFocusChange: (focused) => _focused.value = focused,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Builder(
            builder: (anchor) => Pressable(
              onPressed: () => widget.onMenu(anchor),
              label: 'Options for ${widget.title}',
              padding: EdgeInsets.all(touch ? Space.md : 3),
              child: Icon(Icons.more_horiz, size: touch ? 20 : 15, color: palette.muted),
            ),
          ),
          if (widget.onAddInside != null)
            Pressable(
              onPressed: widget.onAddInside,
              label: 'Add a page inside ${widget.title}',
              padding: const EdgeInsets.all(3),
              child: Icon(Icons.add, size: 15, color: palette.muted),
            ),
        ],
      ),
    );
    final shown = widget.shown;
    if (shown == null) return buttons;
    return ListenableBuilder(
      listenable: Listenable.merge([shown, _focused]),
      child: buttons,
      builder: (context, child) =>
          // Hidden from sight only; screen readers still reach them.
          Opacity(
            opacity: shown.value || _focused.value ? 1 : 0,
            alwaysIncludeSemantics: true,
            child: child,
          ),
    );
  }
}

// Drags the row's page, and takes another page dropped on it inside. On a phone the drag
// starts with a long press; let go without moving, the press opens the page menu instead.
class _Dragging extends StatefulWidget {
  const _Dragging({
    required this.path,
    required this.title,
    required this.onDrop,
    required this.touch,
    required this.onHeld,
    required this.onRest,
    required this.child,
  });

  final String path;
  final String title;
  final void Function(String page, String parent) onDrop;
  final bool touch;
  final void Function(BuildContext anchor) onHeld;
  // Unfolds the page after a drag it takes rests on it; null when it isn't folded.
  final VoidCallback? onRest;
  final Widget child;

  @override
  State<_Dragging> createState() => _DraggingState();
}

class _DraggingState extends State<_Dragging> {
  // How far a long press's drag has gone.
  var _travel = 0.0;
  Timer? _resting;

  @override
  void dispose() {
    _resting?.cancel();
    super.dispose();
  }

  void _ended(DraggableDetails details) {
    if (!details.wasAccepted && _travel < kTouchSlop && mounted) widget.onHeld(context);
  }

  bool _entered(String page) {
    if (!canMoveTo(page, widget.path)) return false;
    _resting?.cancel();
    // A drag resting on a folded page unfolds it (React's UNFOLD_DELAY_MS).
    _resting = Timer(Motion.hoverIntent, () => widget.onRest?.call());
    return true;
  }

  void _left() {
    _resting?.cancel();
    _resting = null;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final path = widget.path;
    final title = widget.title;
    final onDrop = widget.onDrop;
    final child = widget.child;
    return DragTarget<DraggedPage>(
      onWillAcceptWithDetails: (details) => _entered(details.data.path),
      onLeave: (_) => _left(),
      onAcceptWithDetails: (details) {
        _left();
        onDrop(details.data.path, path);
      },
      builder: (context, candidates, _) => DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(Space.radiusSm),
          border: Border.all(
            color: candidates.isEmpty ? palette.focus.withAlpha(0) : palette.focus,
            width: 2,
          ),
        ),
        child: widget.touch
            ? LongPressDraggable<DraggedPage>(
                data: DraggedPage(path),
                dragAnchorStrategy: pointerDragAnchorStrategy,
                onDragStarted: () => _travel = 0,
                onDragUpdate: (details) => _travel += details.delta.distance,
                onDragEnd: _ended,
                feedback: DragFeedback(title: title),
                childWhenDragging: Opacity(opacity: 0.4, child: child),
                child: child,
              )
            : Draggable<DraggedPage>(
                data: DraggedPage(path),
                dragAnchorStrategy: pointerDragAnchorStrategy,
                feedback: DragFeedback(title: title),
                childWhenDragging: Opacity(opacity: 0.4, child: child),
                child: child,
              ),
      ),
    );
  }
}

// The title following the pointer while a row drags.
class DragFeedback extends StatelessWidget {
  const DragFeedback({super.key, required this.title});

  final String title;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Transform.translate(
      offset: const Offset(12, 4),
      child: Container(
        constraints: const BoxConstraints(maxWidth: 240),
        padding: const EdgeInsets.symmetric(horizontal: Space.snug, vertical: Space.tight),
        decoration: BoxDecoration(
          color: palette.raised,
          borderRadius: BorderRadius.circular(Space.radiusSm),
          border: Border.all(color: palette.border),
          boxShadow: Elevation.raised(palette),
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
      onMiddleClick: onMiddleClick,
      selected: open,
      padding: const EdgeInsets.symmetric(horizontal: Space.tight, vertical: Space.xs),
      child: Row(
        children: [
          if (row.icon != null) ...[
            Text(row.icon!, style: const TextStyle(fontSize: 13)),
            const SizedBox(width: 6),
          ],
          Flexible(
            child: folder ? title : MorphSource(path: row.path!, fontSize: Font.ui, child: title),
          ),
          if (row.conflict != null) const _ConflictMark(),
          ?mark,
        ],
      ),
    );
  }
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
          Icons.call_split,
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
