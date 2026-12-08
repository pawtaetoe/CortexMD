// Tabs across the top of the main area (docs/03 §4 item 10): the active one white, bold,
// joined to the page and topped by an accent bar; × on hover and on the active tab; "+"
// opens a New tab. Each chip listens to its own tab, and to whether it is active.
import 'package:flutter/material.dart';

import '../../state/tabs_state.dart';
import '../motion.dart';
import '../pressable.dart';
import '../selector.dart';
import '../tokens.dart';

const _tabWidth = 200.0;

class TabStrip extends StatelessWidget {
  const TabStrip({super.key, required this.tabs});

  final TabsState tabs;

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
                valueListenable: tabs.tabs,
                builder: (context, list, _) => ListView(
                  scrollDirection: Axis.horizontal,
                  shrinkWrap: true,
                  children: [
                    for (final tab in list) TabChip(key: ValueKey(tab.id), tab: tab, tabs: tabs),
                  ],
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.only(left: Space.xs, bottom: Space.xs),
              child: Pressable(
                onPressed: () => tabs.open(const NewTabTarget()),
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

String tabTitle(TabTarget target) => switch (target) {
  PageTarget(:final title) => title,
  NewTabTarget() => 'New tab',
  SettingsTarget() => 'Settings',
  BinTarget() => 'Bin',
};

IconData tabIcon(TabTarget target) => switch (target) {
  PageTarget() => Icons.description_outlined,
  NewTabTarget() => Icons.tab_outlined,
  SettingsTarget() => Icons.settings_outlined,
  BinTarget() => Icons.delete_outline,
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

  @override
  Widget build(BuildContext context) {
    final tab = widget.tab;
    final tabs = widget.tabs;
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: ValueSelector<int, bool>(
        listenable: tabs.activeId,
        select: (id) => id == tab.id,
        builder: (context, active, _) => ValueListenableBuilder<TabTarget>(
          valueListenable: tab.target,
          builder: (context, target, _) => TabFace(
            target: target,
            active: active,
            showClose: active || _hovered,
            onSelect: () => tabs.select(tab.id),
            onClose: () => tabs.close(tab.id),
          ),
        ),
      ),
    );
  }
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
      child: SizedBox(
        width: _tabWidth,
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
