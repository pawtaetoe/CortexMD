// Tabs across the top of the main area (docs/03 §4 item 10): the active one white, bold,
// joined to the page and topped by an accent bar; × on hover and on the active tab; "+"
// opens a New tab. A tab drags to a new place, a bar marking where it lands, or moves with
// Alt+←/→; the tabs slide into place (FLIP). Each chip listens to its own tab, and to
// whether it is active, and is kept across reorders, so a move rebuilds no tab's face.
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../../state/tabs_state.dart';
import '../flip.dart';
import '../motion.dart';
import '../pressable.dart';
import '../selector.dart';
import '../tokens.dart';

const tabWidth = 200.0;

class TabStrip extends StatefulWidget {
  const TabStrip({super.key, required this.tabs});

  final TabsState tabs;

  @override
  State<TabStrip> createState() => _TabStripState();
}

class _TabStripState extends State<TabStrip> {
  // Each tab's chip, built once, so a reorder doesn't rebuild it.
  final _chips = <int, Widget>{};
  // Where each tab was before the last change, for the slide.
  var _order = <int>[];
  var _generation = 0;
  var _slides = <int, int>{};

  TabsState get _tabs => widget.tabs;

  @override
  void initState() {
    super.initState();
    _order = [for (final tab in _tabs.tabs.value) tab.id];
    _tabs.tabs.addListener(_moved);
  }

  @override
  void dispose() {
    _tabs.tabs.removeListener(_moved);
    super.dispose();
  }

  void _moved() {
    final now = [for (final tab in _tabs.tabs.value) tab.id];
    _slides = {
      for (final (at, id) in now.indexed)
        if (_order.contains(id) && _order.indexOf(id) != at) id: _order.indexOf(id) - at,
    };
    _order = now;
    _generation++;
    _chips.removeWhere((id, _) => !now.contains(id));
  }

  Widget _chip(TabEntry tab) =>
      _chips.putIfAbsent(tab.id, () => TabChip(key: ValueKey(tab.id), tab: tab, tabs: _tabs));

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: 'Open pages',
      container: true,
      explicitChildNodes: true,
      child: Container(
        height: Space.tabHeight,
        decoration: BoxDecoration(
          color: palette.sidebar,
          border: Border(bottom: BorderSide(color: palette.border)),
        ),
        padding: const EdgeInsets.only(left: Space.sm),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            Flexible(
              child: ValueListenableBuilder<List<TabEntry>>(
                valueListenable: _tabs.tabs,
                builder: (context, list, _) => ListView(
                  scrollDirection: Axis.horizontal,
                  shrinkWrap: true,
                  children: [
                    for (final tab in list)
                      FlipSlide(
                        key: ValueKey(tab.id),
                        generation: _generation,
                        from: Offset((_slides[tab.id] ?? 0) * tabWidth, 0),
                        child: _chip(tab),
                      ),
                  ],
                ),
              ),
            ),
            _EndDrop(tabs: _tabs),
            Padding(
              padding: const EdgeInsets.only(left: Space.xs, bottom: Space.xs),
              child: Pressable(
                onPressed: () => _tabs.open(const NewTabTarget()),
                label: 'New tab',
                padding: const EdgeInsets.all(5),
                child: Icon(Icons.add, size: 16, color: palette.muted),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

// After the last tab: a tab dropped here goes to the end.
class _EndDrop extends StatelessWidget {
  const _EndDrop({required this.tabs});

  final TabsState tabs;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return DragTarget<TabEntry>(
      onAcceptWithDetails: (details) => tabs.move(details.data.id, tabs.tabs.value.length),
      builder: (context, candidates, _) => SizedBox(
        width: Space.lg,
        height: Space.tabHeight - Space.xs,
        child: Align(
          alignment: Alignment.centerLeft,
          child: _DropBar(shown: candidates.isNotEmpty, colour: palette.accent),
        ),
      ),
    );
  }
}

class _DropBar extends StatelessWidget {
  const _DropBar({required this.shown, required this.colour});

  final bool shown;
  final Color colour;

  @override
  Widget build(BuildContext context) => Container(
    width: 2,
    height: Space.tabHeight - Space.md,
    decoration: BoxDecoration(
      color: shown ? colour : colour.withAlpha(0),
      borderRadius: BorderRadius.circular(1),
    ),
  );
}

String tabTitle(TabTarget target) => switch (target) {
  PageTarget(:final title) => title.isEmpty ? 'Untitled' : title,
  NewTabTarget() => 'New tab',
  SettingsTarget() => 'Settings',
  BinTarget() => 'Bin',
  CalendarTarget() => 'Calendar',
  TasksTarget() => 'Tasks',
  ChangesTarget(:final name) => 'Changes in $name',
  IssuesTarget() => 'Issues',
  AdminTarget(:final repo) => 'Manage $repo',
};

IconData tabIcon(TabTarget target) => switch (target) {
  PageTarget() => Icons.description_outlined,
  NewTabTarget() => Icons.tab_outlined,
  SettingsTarget() => Icons.settings_outlined,
  BinTarget() => Icons.delete_outline,
  CalendarTarget() => Icons.calendar_month_outlined,
  TasksTarget() => Icons.check_circle_outline,
  ChangesTarget() => Icons.update,
  IssuesTarget() => Icons.adjust,
  AdminTarget() => Icons.admin_panel_settings_outlined,
};

class TabChip extends StatefulWidget {
  const TabChip({super.key, required this.tab, required this.tabs});

  final TabEntry tab;
  final TabsState tabs;

  @override
  State<TabChip> createState() => _TabChipState();
}

class _TabChipState extends State<TabChip> {
  var _hovered = false;

  TabEntry get _tab => widget.tab;

  // Alt+←/→ moves the focused tab, read out (docs/03 §4, Reordering).
  void _moveBy(int by) {
    final tabs = widget.tabs;
    final list = tabs.tabs.value;
    final to = list.indexOf(_tab) + by;
    if (to < 0 || to >= list.length) return;
    tabs.move(_tab.id, to);
    final title = tabTitle(_tab.target.value);
    SemanticsService.sendAnnouncement(
      View.of(context),
      'Moved $title to position ${to + 1} of ${list.length}',
      Directionality.of(context),
    );
  }

  @override
  Widget build(BuildContext context) {
    final tabs = widget.tabs;
    final face = MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: ValueSelector<int, bool>(
        listenable: tabs.activeId,
        select: (id) => id == _tab.id,
        builder: (context, active, _) => ValueListenableBuilder<TabTarget>(
          valueListenable: _tab.target,
          builder: (context, target, _) => TabFace(
            target: target,
            active: active,
            showClose: active || _hovered,
            onSelect: () => tabs.select(_tab.id),
            onClose: () => tabs.close(_tab.id),
          ),
        ),
      ),
    );
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.arrowLeft, alt: true): () => _moveBy(-1),
        const SingleActivator(LogicalKeyboardKey.arrowRight, alt: true): () => _moveBy(1),
      },
      child: DragTarget<TabEntry>(
        onWillAcceptWithDetails: (details) => details.data != _tab,
        onAcceptWithDetails: (details) {
          final list = tabs.tabs.value;
          final from = list.indexOf(details.data);
          final at = list.indexOf(_tab);
          // Lands before this tab; moving right, the gap it leaves shifts the place by one.
          tabs.move(details.data.id, from < at ? at - 1 : at);
        },
        builder: (context, candidates, _) => Stack(
          children: [
            Draggable<TabEntry>(
              data: _tab,
              axis: Axis.horizontal,
              feedback: _TabGhost(tab: _tab),
              childWhenDragging: Opacity(opacity: 0.4, child: face),
              child: face,
            ),
            Positioned(
              left: 0,
              top: Space.xs,
              child: _DropBar(shown: candidates.isNotEmpty, colour: Palette.of(context).accent),
            ),
          ],
        ),
      ),
    );
  }
}

class _TabGhost extends StatelessWidget {
  const _TabGhost({required this.tab});

  final TabEntry tab;

  @override
  Widget build(BuildContext context) => Opacity(
    opacity: 0.9,
    child: Material(
      type: MaterialType.transparency,
      child: TabFace(
        target: tab.target.value,
        active: true,
        showClose: false,
        onSelect: () {},
        onClose: () {},
      ),
    ),
  );
}

// A tab's look; public so render-scope tests can count its rebuilds.
class TabFace extends StatelessWidget {
  const TabFace({
    super.key,
    required this.target,
    required this.active,
    required this.showClose,
    required this.onSelect,
    required this.onClose,
  });

  final TabTarget target;
  final bool active;
  final bool showClose;
  final VoidCallback onSelect;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final title = tabTitle(target);
    return Semantics(
      selected: active,
      label: title,
      hint: 'Alt and arrow keys move the tab',
      child: SizedBox(
        width: tabWidth,
        height: Space.tabHeight - Space.xs,
        child: Stack(
          children: [
            Positioned.fill(
              child: AnimatedContainer(
                duration: Motion.colour,
                margin: const EdgeInsets.only(right: 2),
                decoration: BoxDecoration(
                  color: active ? palette.page : palette.sidebar,
                  borderRadius: const BorderRadius.vertical(top: Radius.circular(Space.radius)),
                  border: active
                      ? Border(
                          left: BorderSide(color: palette.border),
                          right: BorderSide(color: palette.border),
                          top: BorderSide(color: palette.border),
                        )
                      : null,
                ),
              ),
            ),
            if (active)
              Positioned(
                left: Space.sm,
                right: Space.sm + 2,
                top: 0,
                child: Container(
                  height: 2,
                  decoration: BoxDecoration(
                    color: palette.accent,
                    borderRadius: BorderRadius.circular(1),
                  ),
                ),
              ),
            Positioned.fill(
              right: 2,
              child: Pressable(
                onPressed: onSelect,
                onMiddleClick: onClose,
                fill: const Color(0x00000000),
                selected: false,
                padding: const EdgeInsets.only(left: Space.sm, right: Space.xs),
                child: Row(
                  children: [
                    Icon(tabIcon(target), size: 14, color: palette.muted),
                    const SizedBox(width: 6),
                    Expanded(
                      child: Text(
                        title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: Font.ui - 1,
                          color: active ? palette.text : palette.muted,
                          fontWeight: active ? FontWeight.w600 : FontWeight.w400,
                        ),
                      ),
                    ),
                    Opacity(
                      opacity: showClose ? 1 : 0,
                      child: Pressable(
                        onPressed: showClose ? onClose : null,
                        label: 'Close $title',
                        padding: const EdgeInsets.all(2),
                        child: Icon(Icons.close, size: 13, color: palette.muted),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
