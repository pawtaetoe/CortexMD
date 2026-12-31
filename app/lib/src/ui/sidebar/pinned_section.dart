// The Pinned section at the top of the sidebar (docs/03 §4; the React app's Sidebar): the
// pages pinned from the page menu, in the user's order, over the trees. A row opens
// its page and has the page menu, as a tree row does; it drags to a new place, a bar marking
// where it lands, or moves with Alt+↑/↓. It rebuilds when the pins or the trees change, never
// with the sections under it.
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../keys.dart';
import '../kit/app_icons.dart';
import '../page/page_menu.dart';
import '../kit/held_draggable.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../title_morph.dart';
import '../kit/tokens.dart';
import 'agent_count.dart';
import 'section_heading.dart';
import 'tree_row.dart';

// A pinned row being dragged to a new place.
@immutable
class _DraggedPin {
  const _DraggedPin(this.path);

  final String path;
}

class PinnedSection extends StatelessWidget {
  const PinnedSection({
    super.key,
    required this.workspace,
    required this.onOpen,
    this.touch = false,
  });

  final Workspace workspace;
  final PageOpener onOpen;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final sidebar = workspace.sidebar;
    final pins = workspace.pins;
    return ListenableBuilder(
      listenable: Listenable.merge([pins.paths, sidebar.treesShown]),
      builder: (context, _) {
        // A pin whose page isn't listed (gone, or its side closed) waits unshown.
        final shown = [
          for (final path in pins.paths.value)
            if (sidebar.titleOf(path) case final title?) (path, title),
        ];
        if (shown.isEmpty) {
          return const SliverToBoxAdapter();
        }
        final extent = rowExtentOf(context, touch: touch);
        return SliverToBoxAdapter(
          child: Semantics(
            container: true,
            explicitChildNodes: true,
            child: Padding(
              padding: const EdgeInsets.only(bottom: Space.sm),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const GroupHeading('Pinned'),
                  for (final (at, (path, title)) in shown.indexed)
                    PinnedRow(
                      key: ValueKey(path),
                      workspace: workspace,
                      path: path,
                      title: title,
                      icon: sidebar.iconOf(path),
                      agentThreads: sidebar.agentThreadsOf(path),
                      extent: extent,
                      place: at,
                      count: shown.length,
                      above: at > 0 ? shown[at - 1].$1 : null,
                      below: at < shown.length - 1 ? shown[at + 1].$1 : null,
                      onOpen: onOpen,
                      touch: touch,
                    ),
                  _EndDrop(workspace: workspace),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

// One pinned page; public so render-scope tests can count its rebuilds.
class PinnedRow extends StatelessWidget {
  const PinnedRow({
    super.key,
    required this.workspace,
    required this.path,
    required this.title,
    required this.icon,
    this.agentThreads = 0,
    required this.extent,
    required this.place,
    required this.count,
    required this.above,
    required this.below,
    required this.onOpen,
    required this.touch,
  });

  final Workspace workspace;
  final String path;
  final String title;
  final String? icon;
  final int agentThreads;
  // The row's height, the same as a tree row's.
  final double extent;
  // Its place among the pins shown, how many show, and the pins shown next to it.
  final int place;
  final int count;
  final String? above;
  final String? below;
  final PageOpener onOpen;
  final bool touch;

  // Moves the pin past the one shown above or below it, read out (as tabs do with Alt+←/→).
  // Pins kept unshown in between keep their places.
  void _moveBy(BuildContext context, int by) {
    final next = by < 0 ? above : below;
    if (next == null) return;
    final pins = workspace.pins;
    pins.move(path, pins.paths.value.indexOf(next));
    SemanticsService.sendAnnouncement(
      View.of(context),
      'Moved $title to position ${place + by + 1} of $count',
      Directionality.of(context),
    );
  }

  @override
  Widget build(BuildContext context) {
    final body = ValueSelector<String?, bool>(
      listenable: workspace.tabs.currentPath,
      select: (current) => current == path,
      builder: (context, open, _) => PinnedBody(
        title: title,
        icon: icon,
        agentThreads: agentThreads,
        path: path,
        open: open,
        onPressed: () => onOpen(path, title, clickIntent()),
        onMiddleClick: () => onOpen(path, title, clickIntent(middle: true)),
      ),
    );
    final row = PageRow(
      path: path,
      title: title,
      touch: touch,
      writable: false,
      onMenu: (anchor, path, {at}) =>
          showMenuFrom(anchor, pageMenu(anchor, workspace, path), at: at),
      onAddInside: (_) {},
      builder: (withActions, menu) => Padding(
        padding: const EdgeInsets.only(left: Space.xs),
        child: withActions(
          _Reordering(workspace: workspace, path: path, title: title, onHeld: menu, child: body),
        ),
      ),
    );
    return SizedBox(
      height: extent,
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.arrowUp, alt: true): () => _moveBy(context, -1),
          const SingleActivator(LogicalKeyboardKey.arrowDown, alt: true): () => _moveBy(context, 1),
        },
        child: Semantics(hint: touch ? null : 'Alt and arrow keys move the pin', child: row),
      ),
    );
  }
}

// A pinned row's pressable part, its mark lit while its page is open.
class PinnedBody extends StatelessWidget {
  const PinnedBody({
    super.key,
    required this.title,
    required this.icon,
    this.agentThreads = 0,
    required this.path,
    required this.open,
    required this.onPressed,
    required this.onMiddleClick,
  });

  final String title;
  final String? icon;
  final int agentThreads;
  final String path;
  final bool open;
  final VoidCallback onPressed;
  final VoidCallback onMiddleClick;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: onPressed,
      onMiddleClick: onMiddleClick,
      selected: open,
      // The row's own height centres the text; room above and below it never squeezes it.
      padding: const EdgeInsets.symmetric(horizontal: Space.tight, vertical: Space.xs),
      child: Row(
        children: [
          SizedBox(
            width: 20,
            child: icon != null
                ? Text(icon!, style: const TextStyle(fontSize: 13))
                : Icon(AppIcons.pinned, size: 14, color: palette.faint),
          ),
          const SizedBox(width: 4),
          Expanded(
            child: Align(
              alignment: Alignment.centerLeft,
              child: MorphSource(
                path: path,
                fontSize: Font.ui,
                child: Text(
                  title.isEmpty ? 'Untitled' : title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: Font.ui,
                    color: palette.text,
                    fontWeight: open ? FontWeight.w600 : FontWeight.w400,
                  ),
                ),
              ),
            ),
          ),
          AgentCount(agentThreads),
        ],
      ),
    );
  }
}

// Drags a pinned row, and takes another dropped on it, landing before it.
class _Reordering extends StatelessWidget {
  const _Reordering({
    required this.workspace,
    required this.path,
    required this.title,
    required this.onHeld,
    required this.child,
  });

  final Workspace workspace;
  final String path;
  final String title;
  final void Function(BuildContext anchor) onHeld;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final pins = workspace.pins;
    return DragTarget<_DraggedPin>(
      onWillAcceptWithDetails: (details) => details.data.path != path,
      onAcceptWithDetails: (details) {
        final list = pins.paths.value;
        final from = list.indexOf(details.data.path);
        final at = list.indexOf(path);
        // Lands before this pin; moving down, the gap it leaves shifts the place by one.
        pins.move(details.data.path, from < at ? at - 1 : at);
      },
      builder: (context, candidates, _) => Stack(
        // A touch row's body fills its height, and so takes a tap anywhere in it.
        fit: StackFit.passthrough,
        children: [
          HeldDraggable<_DraggedPin>(
            data: _DraggedPin(path),
            axis: Axis.vertical,
            dragAnchorStrategy: pointerDragAnchorStrategy,
            onHeld: onHeld,
            feedback: DragFeedback(title: title),
            childWhenDragging: Opacity(opacity: 0.4, child: child),
            child: child,
          ),
          Positioned(
            left: 0,
            right: 0,
            top: 0,
            child: _DropLine(shown: candidates.isNotEmpty, colour: palette.accent),
          ),
        ],
      ),
    );
  }
}

// Under the last pin: a pin dropped here goes to the end.
class _EndDrop extends StatelessWidget {
  const _EndDrop({required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final pins = workspace.pins;
    return DragTarget<_DraggedPin>(
      onAcceptWithDetails: (details) => pins.move(details.data.path, pins.paths.value.length),
      builder: (context, candidates, _) => SizedBox(
        height: Space.xs,
        child: Align(
          alignment: Alignment.topCenter,
          child: _DropLine(shown: candidates.isNotEmpty, colour: palette.accent),
        ),
      ),
    );
  }
}

class _DropLine extends StatelessWidget {
  const _DropLine({required this.shown, required this.colour});

  final bool shown;
  final Color colour;

  @override
  Widget build(BuildContext context) => Container(
    height: 2,
    decoration: BoxDecoration(
      color: shown ? colour : colour.withAlpha(0),
      borderRadius: BorderRadius.circular(1),
    ),
  );
}
