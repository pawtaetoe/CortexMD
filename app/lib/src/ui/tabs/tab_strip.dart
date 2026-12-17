// Tabs across the top of the main area (docs/03 §4 item 10): the active one white, bold,
// joined to the page and topped by an accent bar; × on hover and on the active tab; "+"
// opens a New tab. A tab drags to a new place, a bar marking where it lands, or moves with
// Alt+←/→; the tabs slide into place (FLIP). Each chip listens to its own tab, and to
// whether it is active, and is kept across reorders, so a move rebuilds no tab's face.
// Tabs narrow as more open, as a browser's do; past their narrowest the strip scrolls
// sideways (wheel, shift-wheel or trackpad) with fading ends, the active tab is scrolled
// into view, and "⌄" lists every open tab. The tabs are one tab stop, on the active tab:
// ←/→ (round from the ends), Home and End move focus along them, Enter or Space shows the
// focused tab and Delete closes it, focus going to the tab shown after.
import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../../state/sidebar_state.dart';
import '../../state/tabs_state.dart';
import '../kit/flip.dart';
import '../keys.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../kit/tokens.dart';
import '../kit/wheel_scroll.dart';

// A tab's width with room to spare, and the narrowest it gets before the strip scrolls.
const tabWidth = 200.0;
const minTabWidth = 132.0;

// What the drop slot after the tabs and each button at the end take.
const _endDrop = Space.lg;
const _endButton = 34.0;

// A tab's room above and below its title, and the title's line as a share of its size.
const _tabPad = Space.snug;
const _tabLine = 1.2;

// The strip's height: one line of the reader's text size with room around it, never under
// 40 px. A tab and its drop marks take their heights from it.
double tabHeightOf(BuildContext context) {
  final text = MediaQuery.textScalerOf(context).scale(Font.small);
  return math.max(Space.tabHeight, text * _tabLine + 2 * _tabPad + Space.xs);
}

// The fades over hidden tabs at each end.
const _fadeWidth = 28.0;

// A scroll to the active tab, as long as a FLIP slide.
const _reveal = Duration(milliseconds: 180);

class TabStrip extends StatefulWidget {
  const TabStrip({super.key, required this.tabs, this.icons});

  final TabsState tabs;
  // The pages' emoji, shown on their tabs.
  final SidebarState? icons;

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
  // Tabs opened by the last change, which fade in once.
  var _fresh = <int>{};
  final _scroll = ScrollController();
  // Whether tabs hide past the start and the end, for the fades.
  final _hidden = ValueNotifier<(bool, bool)>((false, false));
  // Each tab's width as last laid out.
  var _width = tabWidth;
  // Each tab's focus; only the focused tab, else the active one, is in the Tab order.
  final _focus = <int, FocusNode>{};

  TabsState get _tabs => widget.tabs;

  @override
  void initState() {
    super.initState();
    _order = [for (final tab in _tabs.tabs.value) tab.id];
    _tabs.tabs.addListener(_moved);
    _tabs.activeId.addListener(_revealActive);
    _tabs.activeId.addListener(_setStop);
  }

  @override
  void dispose() {
    _tabs.tabs.removeListener(_moved);
    _tabs.activeId.removeListener(_revealActive);
    _tabs.activeId.removeListener(_setStop);
    for (final node in _focus.values) {
      node.dispose();
    }
    _scroll.dispose();
    _hidden.dispose();
    super.dispose();
  }

  FocusNode _focusOf(int id) => _focus.putIfAbsent(id, () {
    final node = FocusNode(debugLabel: 'Tab $id', skipTraversal: id != _tabs.activeId.value);
    // After the focus manager's pass, which can't take changes while it runs.
    node.addListener(() => scheduleMicrotask(() => mounted ? _setStop() : null));
    return node;
  });

  // The tab stop sits on the focused tab, else on the active one.
  void _setStop() {
    final focused = _focus.entries.where((entry) => entry.value.hasFocus).firstOrNull?.key;
    final stop = focused ?? _tabs.activeId.value;
    for (final MapEntry(key: id, value: node) in _focus.entries) {
      node.skipTraversal = id != stop;
    }
  }

  void _focusTab(int id) {
    final node = _focus[id];
    if (node == null) return;
    node.requestFocus();
    final shown = node.context;
    if (shown != null) Scrollable.ensureVisible(shown, alignment: 0.5);
  }

  // ←/→, Home, End and Delete on a focused tab (Alt+←/→ the tab takes first, to move it).
  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    final ids = [for (final tab in _tabs.tabs.value) tab.id];
    final at = ids.indexWhere((id) => _focus[id]?.hasFocus ?? false);
    if (at < 0 || HardwareKeyboard.instance.isAltPressed) return KeyEventResult.ignored;
    final key = event.logicalKey;
    final int? to = switch (key) {
      LogicalKeyboardKey.arrowRight => (at + 1) % ids.length,
      LogicalKeyboardKey.arrowLeft => (at - 1 + ids.length) % ids.length,
      LogicalKeyboardKey.home => 0,
      LogicalKeyboardKey.end => ids.length - 1,
      _ => null,
    };
    if (to != null) {
      _focusTab(ids[to]);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.delete && event is KeyDownEvent) {
      _tabs.close(ids[at]);
      // Once the strip has rebuilt, focus goes to the tab shown now.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _focusTab(_tabs.activeId.value);
      });
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  // Once laid out, scrolls the active tab fully into view, if it isn't.
  void _revealActive() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (!mounted || !_scroll.hasClients) return;
    final at = _tabs.tabs.value.indexWhere((tab) => tab.id == _tabs.activeId.value);
    if (at < 0) return;
    final position = _scroll.position;
    // Clear of the fades, so its title and × show whole.
    final start = at * _width - _fadeWidth;
    final end = (at + 1) * _width + _fadeWidth;
    final double to;
    if (start < position.pixels) {
      to = start;
    } else if (end > position.pixels + position.viewportDimension) {
      to = end - position.viewportDimension;
    } else {
      return;
    }
    final clamped = to.clamp(position.minScrollExtent, position.maxScrollExtent);
    Motion.reduced(context)
        ? _scroll.jumpTo(clamped)
        : _scroll.animateTo(clamped, duration: _reveal, curve: Motion.curve);
  });

  // A vertical wheel turn scrolls the tabs sideways, with the wheel's momentum; a sideways
  // one (shift-wheel, a trackpad) the list takes itself.
  void _wheel(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || event.scrollDelta.dx != 0) return;
    if (!_scroll.hasClients || _scroll.position.maxScrollExtent <= 0) return;
    GestureBinding.instance.pointerSignalResolver.register(event, (event) {
      final turned = event as PointerScrollEvent;
      WheelMomentum.turn(_scroll.position, turned.scrollDelta.dy, turned.timeStamp);
    });
  }

  bool _measured(ScrollMetrics metrics) {
    final hidden = (
      metrics.pixels > metrics.minScrollExtent + 0.5,
      metrics.pixels < metrics.maxScrollExtent - 0.5,
    );
    if (hidden != _hidden.value) _hidden.value = hidden;
    return false;
  }

  void _moved() {
    final now = [for (final tab in _tabs.tabs.value) tab.id];
    _slides = {
      for (final (at, id) in now.indexed)
        if (_order.contains(id) && _order.indexOf(id) != at) id: _order.indexOf(id) - at,
    };
    _fresh = {
      for (final id in now)
        if (!_order.contains(id)) id,
    };
    _order = now;
    _generation++;
    _chips.removeWhere((id, _) => !now.contains(id));
    final gone = [
      for (final id in _focus.keys)
        if (!now.contains(id)) id,
    ];
    final nodes = [for (final id in gone) _focus.remove(id)!];
    // Their tabs leave the tree in the next frame; the nodes go after.
    if (nodes.isNotEmpty) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        for (final node in nodes) {
          node.dispose();
        }
      });
    }
  }

  Widget _chip(TabEntry tab) => _chips.putIfAbsent(
    tab.id,
    () => TabChip(
      key: ValueKey(tab.id),
      tab: tab,
      tabs: _tabs,
      icons: widget.icons,
      focusNode: _focusOf(tab.id),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: 'Open pages',
      container: true,
      explicitChildNodes: true,
      child: Container(
        height: tabHeightOf(context),
        decoration: BoxDecoration(
          color: palette.sidebar,
          border: Border(bottom: BorderSide(color: palette.border)),
        ),
        padding: const EdgeInsets.only(left: Space.sm),
        child: ValueListenableBuilder<List<TabEntry>>(
          valueListenable: _tabs.tabs,
          builder: (context, list, _) => LayoutBuilder(
            builder: (context, constraints) {
              // Tabs share the room the end buttons leave, down to their narrowest; past
              // that the strip scrolls and "⌄" lists them.
              var room = constraints.maxWidth - _endDrop - _endButton;
              final overflows = list.length * minTabWidth > room;
              if (overflows) room -= _endButton;
              _width = (room / list.length).clamp(minTabWidth, tabWidth);
              return Row(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  SizedBox(
                    width: (list.length * _width).clamp(0, room),
                    child: _list(list, palette),
                  ),
                  _EndDrop(tabs: _tabs),
                  _EndButton(
                    onPressed: (_) => _tabs.open(const NewTabTarget()),
                    label: 'New tab',
                    tooltip: 'New tab (${keyLabel('T')})',
                    icon: Icons.add,
                  ),
                  if (overflows)
                    _EndButton(
                      onPressed: _showAll,
                      label: 'All open tabs',
                      icon: Icons.expand_more,
                    ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }

  Widget _list(List<TabEntry> list, Palette palette) => Stack(
    children: [
      NotificationListener<ScrollMetricsNotification>(
        onNotification: (note) => _measured(note.metrics),
        child: NotificationListener<ScrollNotification>(
          onNotification: (note) => _measured(note.metrics),
          child: Listener(
            onPointerSignal: _wheel,
            // Every tab stays built, so scrolling builds none afresh.
            child: SingleChildScrollView(
              controller: _scroll,
              scrollDirection: Axis.horizontal,
              child: Focus(
                canRequestFocus: false,
                skipTraversal: true,
                onKeyEvent: _key,
                child: Row(
                  children: [
                    for (final tab in list)
                      SizedBox(
                        key: ValueKey(tab.id),
                        width: _width,
                        child: FlipSlide(
                          generation: _generation,
                          from: Offset((_slides[tab.id] ?? 0) * _width, 0),
                          fadeIn: _fresh.contains(tab.id),
                          child: _chip(tab),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
      ValueListenableBuilder<(bool, bool)>(
        valueListenable: _hidden,
        builder: (context, hidden, _) => Positioned.fill(
          child: IgnorePointer(
            child: Row(
              children: [
                _Fade(shown: hidden.$1, colour: palette.sidebar, from: Alignment.centerLeft),
                const Spacer(),
                _Fade(shown: hidden.$2, colour: palette.sidebar, from: Alignment.centerRight),
              ],
            ),
          ),
        ),
      ),
    ],
  );

  // Every open tab, the active one checked; choosing one shows it.
  void _showAll(BuildContext button) => showMenuFrom(button, [
    for (final tab in _tabs.tabs.value)
      MenuEntry(
        tabTitle(tab.target.value),
        () => _tabs.select(tab.id),
        icon: tabIcon(tab.target.value),
        checked: tab.id == _tabs.activeId.value,
      ),
  ]);
}

// A button after the tabs, a fixed width so the tabs' room is known.
class _EndButton extends StatelessWidget {
  const _EndButton({
    required this.onPressed,
    required this.label,
    required this.icon,
    this.tooltip,
  });

  final ValueChanged<BuildContext> onPressed;
  final String label;
  final IconData icon;
  // Shown on hover, with the shortcut; the label otherwise.
  final String? tooltip;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return SizedBox(
      width: _endButton,
      child: Padding(
        padding: const EdgeInsets.only(left: Space.xs, bottom: Space.xs),
        child: Tooltip(
          message: tooltip ?? label,
          excludeFromSemantics: true,
          child: Pressable(
            onPressed: () => onPressed(context),
            label: label,
            padding: const EdgeInsets.all(5),
            child: Icon(icon, size: 16, color: palette.muted),
          ),
        ),
      ),
    );
  }
}

// The strip's colour fading over tabs hidden past an end.
class _Fade extends StatelessWidget {
  const _Fade({required this.shown, required this.colour, required this.from});

  final bool shown;
  final Color colour;
  final Alignment from;

  @override
  Widget build(BuildContext context) => AnimatedOpacity(
    opacity: shown ? 1 : 0,
    duration: Motion.colour,
    curve: Motion.curve,
    child: Container(
      width: _fadeWidth,
      decoration: BoxDecoration(
        gradient: LinearGradient(begin: from, end: -from, colors: [colour, colour.withAlpha(0)]),
      ),
    ),
  );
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
        height: tabHeightOf(context) - Space.xs,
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
    height: tabHeightOf(context) - Space.md,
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
  CalendarTarget(:final name) => name ?? 'Calendar',
  TasksTarget() => 'Tasks',
  ChangesTarget(:final name) => 'Changes in $name',
  IssuesTarget(:final section, :final name) => _scoped('Issues', section, name),
  PullsTarget(:final section, :final name) => _scoped('Pull requests', section, name),
  CodeTarget(:final section, :final name) => _scoped('Code', section, name),
  RunsTarget(:final section, :final name) => _scoped('CI runs', section, name),
  RunDetailTarget(:final section, :final name, :final workflow, :final run) => _scoped(
    '${workflow ?? 'Run'} #$run',
    section,
    name,
  ),
  AdminTarget(:final repo) => 'Manage $repo',
};

// A section's view named after its section, but for Local's.
String _scoped(String view, String section, String name) =>
    section == localSection ? view : '$view: $name';

IconData tabIcon(TabTarget target) => switch (target) {
  PageTarget() => Icons.description_outlined,
  NewTabTarget() => Icons.tab_outlined,
  SettingsTarget() => Icons.settings_outlined,
  BinTarget() => Icons.delete_outline,
  CalendarTarget() => Icons.calendar_month_outlined,
  TasksTarget() => Icons.check_circle_outline,
  ChangesTarget() => Icons.update,
  IssuesTarget() => Icons.adjust,
  PullsTarget() => Icons.call_split,
  CodeTarget() => Icons.code,
  RunsTarget() || RunDetailTarget() => Icons.play_circle_outline,
  AdminTarget() => Icons.admin_panel_settings_outlined,
};

class TabChip extends StatefulWidget {
  const TabChip({super.key, required this.tab, required this.tabs, this.icons, this.focusNode});

  final TabEntry tab;
  final TabsState tabs;
  final SidebarState? icons;
  final FocusNode? focusNode;

  @override
  State<TabChip> createState() => _TabChipState();
}

class _TabChipState extends State<TabChip> {
  var _hovered = false;
  final _ghostWidth = ValueNotifier<double>(tabWidth);

  TabEntry get _tab => widget.tab;

  @override
  void dispose() {
    _ghostWidth.dispose();
    super.dispose();
  }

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
          builder: (context, target, _) {
            Widget face(String? emoji) => TabFace(
              target: target,
              emoji: emoji,
              active: active,
              showClose: active || _hovered,
              focusNode: widget.focusNode,
              onSelect: () => tabs.select(_tab.id),
              onClose: () => tabs.close(_tab.id),
            );
            final icons = widget.icons;
            if (icons == null || target is! PageTarget) return face(null);
            // Only a change to this page's emoji rebuilds the face.
            return ValueSelector<int, String?>(
              listenable: icons.treesShown,
              select: (_) => icons.iconOf(target.path),
              builder: (context, emoji, _) => face(emoji),
            );
          },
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
              feedback: _TabGhost(tab: _tab, width: _ghostWidth),
              onDragStarted: () => _ghostWidth.value = context.size?.width ?? tabWidth,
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
  const _TabGhost({required this.tab, required this.width});

  final TabEntry tab;
  // The tab's width when the drag began.
  final ValueListenable<double> width;

  @override
  Widget build(BuildContext context) => Opacity(
    opacity: 0.9,
    child: Material(
      type: MaterialType.transparency,
      child: SizedBox(
        width: width.value,
        child: TabFace(
          target: tab.target.value,
          active: true,
          showClose: false,
          onSelect: () {},
          onClose: () {},
        ),
      ),
    ),
  );
}

// A tab's look; public so render-scope tests can count its rebuilds.
class TabFace extends StatelessWidget {
  const TabFace({
    super.key,
    required this.target,
    this.emoji,
    required this.active,
    required this.showClose,
    required this.onSelect,
    required this.onClose,
    this.focusNode,
  });

  final TabTarget target;
  // The page's emoji, in place of the page icon.
  final String? emoji;
  final bool active;
  final bool showClose;
  final FocusNode? focusNode;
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
      // As wide as the strip gives it.
      child: SizedBox(
        width: double.infinity,
        height: tabHeightOf(context) - Space.xs,
        child: Stack(
          children: [
            Positioned.fill(
              child: AnimatedContainer(
                duration: Motion.colour,
                margin: const EdgeInsets.only(right: Space.xxs),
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
                focusNode: focusNode,
                fill: Palette.clear,
                selected: false,
                padding: const EdgeInsets.only(left: Space.sm, right: Space.xs),
                child: Row(
                  children: [
                    SizedBox(
                      width: 16,
                      child: emoji == null
                          ? Icon(tabIcon(target), size: 14, color: palette.muted)
                          : Text(
                              emoji!,
                              textAlign: TextAlign.center,
                              style: const TextStyle(fontSize: Font.small),
                            ),
                    ),
                    const SizedBox(width: 6),
                    Expanded(
                      child: Text(
                        title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: Font.small,
                          color: active ? palette.text : palette.muted,
                          fontWeight: active ? FontWeight.w600 : FontWeight.w400,
                        ),
                      ),
                    ),
                    // Out of the Tab order: Delete on the tab, or the close key, closes it.
                    Opacity(
                      opacity: showClose ? 1 : 0,
                      child: ExcludeFocus(
                        child: Tooltip(
                          message: showClose ? 'Close tab (${keyLabel('W')})' : '',
                          excludeFromSemantics: true,
                          child: Pressable(
                            onPressed: showClose ? onClose : null,
                            label: 'Close $title',
                            padding: const EdgeInsets.all(Space.xxs),
                            child: Icon(Icons.close, size: 13, color: palette.muted),
                          ),
                        ),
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
