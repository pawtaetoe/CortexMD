part of 'tab_strip.dart';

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
  PageTarget() => AppIcons.page,
  NewTabTarget() => AppIcons.newTabPage,
  SettingsTarget() => AppIcons.settings,
  BinTarget() => AppIcons.bin,
  CalendarTarget() => AppIcons.calendar,
  TasksTarget() => AppIcons.tasks,
  ChangesTarget() => AppIcons.changes,
  IssuesTarget() => AppIcons.issues,
  PullsTarget() => AppIcons.pullRequest,
  CodeTarget() => AppIcons.githubCode,
  RunsTarget() || RunDetailTarget() => AppIcons.runs,
  AdminTarget() => AppIcons.repoAdmin,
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
            HeldDraggable<TabEntry>(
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

// A tab's ×. Under the pointer it is inked on a deeper fill, apart from the tab's own hover.
// Out of the Tab order: Delete on the tab, or the close key, closes it.
class _CloseTab extends StatefulWidget {
  const _CloseTab({required this.title, required this.shown, required this.onClose});

  final String title;
  final bool shown;
  final VoidCallback onClose;

  @override
  State<_CloseTab> createState() => _CloseTabState();
}

class _CloseTabState extends State<_CloseTab> {
  var _hovered = false;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = widget.shown;
    return Opacity(
      opacity: shown ? 1 : 0,
      child: ExcludeFocus(
        child: MouseRegion(
          onEnter: (_) => setState(() => _hovered = true),
          onExit: (_) => setState(() => _hovered = false),
          child: Tooltip(
            message: shown ? 'Close tab (${keyLabel('W')})' : '',
            excludeFromSemantics: true,
            child: Pressable(
              onPressed: shown ? widget.onClose : null,
              label: 'Close ${widget.title}',
              fill: palette.selected.withAlpha(0),
              hoverFill: palette.selected,
              radius: Space.radiusMark,
              padding: const EdgeInsets.all(Space.xs),
              child: Icon(AppIcons.close, size: 13, color: _hovered ? palette.text : palette.muted),
            ),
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
              top: Space.xs,
              right: Space.xxs,
              bottom: Space.xs,
              child: Pressable(
                onPressed: onSelect,
                onMiddleClick: onClose,
                focusNode: focusNode,
                selected: false,
                padding: const EdgeInsets.only(left: Space.sm, right: Space.xs),
                child: Row(
                  children: [
                    SizedBox(
                      width: 18,
                      child: emoji == null
                          ? Icon(
                              tabIcon(target),
                              size: 16,
                              color: active ? palette.text : palette.faint,
                            )
                          : Text(
                              emoji!,
                              textAlign: TextAlign.center,
                              style: const TextStyle(fontSize: Font.small),
                            ),
                    ),
                    const SizedBox(width: 6),
                    // Takes the spare room, so the × stays at the tab's end.
                    Expanded(
                      child: CutText(
                        title,
                        style: TextStyle(
                          fontSize: Font.ui,
                          color: active ? palette.text : palette.muted,
                          fontWeight: active ? FontWeight.w600 : FontWeight.w400,
                        ),
                      ),
                    ),
                    const SizedBox(width: Space.xxs),
                    _CloseTab(title: title, shown: showClose, onClose: onClose),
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
