part of 'tree_row.dart';

// A page's row with its ⋯ (and, on desktop, "+" to add a page inside), shown while the
// pointer is over the row or the keyboard is on them, always on touch. A right-click, the
// Menu key or Shift+F10 opens the page menu too; on touch a long press does. The row stays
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
    required this.currentPath,
    required this.builder,
  });

  final String path;
  final String title;
  final bool touch;
  final bool writable;
  final RowMenu onMenu;
  final void Function(String parent) onAddInside;
  final ValueListenable<String?> currentPath;
  // The row, given a wrapper adding the buttons after its title, then `end`, all on the row's
  // one fill, and the menu opener a long press calls.
  final Widget Function(
    Widget Function(Widget main, {Widget? end}) withActions,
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
    final phone = isPhone(context);
    final actions = _RowActions(
      title: widget.title,
      shown: widget.touch ? null : _hovered,
      onMenu: _open,
      onAddInside: widget.writable && !widget.touch ? () => widget.onAddInside(widget.path) : null,
    );
    // A sheet on the desk while its page is open, lit under the pointer or an open menu.
    Widget withActions(Widget main, {Widget? end}) => _RowFill(
      path: widget.path,
      currentPath: widget.currentPath,
      lit: _hovered,
      child: Row(
        crossAxisAlignment: widget.touch ? CrossAxisAlignment.stretch : CrossAxisAlignment.center,
        children: [
          Expanded(child: main),
          if (!phone) actions,
          ?end,
        ],
      ),
    );
    Widget row = widget.builder(withActions, _open);
    // A row its section can't drag still opens its menu on a long press (the Options button
    // is the visible way).
    if (widget.touch && !widget.writable) {
      row = GestureDetector(onLongPress: _menu, child: row);
    }
    if (phone) {
      row = Semantics(
        customSemanticsActions: {
          CustomSemanticsAction(label: 'Options for ${widget.title}'): _menu,
        },
        child: row,
      );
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
          // Tab goes from the name to the row's own buttons, not to the next name.
          child: FocusArea(child: row),
        ),
      ),
    );
  }
}

class _RowFill extends StatelessWidget {
  const _RowFill({
    required this.path,
    required this.currentPath,
    required this.lit,
    required this.child,
  });

  final String path;
  final ValueListenable<String?> currentPath;
  final ValueListenable<bool> lit;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueSelector<String?, bool>(
      listenable: currentPath,
      select: (current) => current == path,
      child: child,
      builder: (context, open, child) => ValueListenableBuilder<bool>(
        valueListenable: lit,
        child: child,
        builder: (context, lit, child) => AnimatedContainer(
          duration: Motion.colourFor(context),
          curve: Motion.curve,
          decoration: BoxDecoration(
            color: open
                ? palette.lifted
                : lit
                ? palette.hover
                : palette.hover.withAlpha(0),
            borderRadius: BorderRadius.circular(Space.radius),
            boxShadow: open ? Elevation.lift(palette) : null,
          ),
          // The open row is paper, which the soft hover shows on.
          child: TintedSurface(tinted: !open, child: child!),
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
  // Whether the pointer is over the row; null on touch, where they always show.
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
              child: Icon(AppIcons.more, size: touch ? 20 : 16, color: palette.muted),
            ),
          ),
          if (widget.onAddInside != null)
            Pressable(
              onPressed: widget.onAddInside,
              label: 'Add a page inside ${widget.title}',
              padding: const EdgeInsets.all(3),
              child: Icon(AppIcons.newPage, size: 16, color: palette.muted),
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
