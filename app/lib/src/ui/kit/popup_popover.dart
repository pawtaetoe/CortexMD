part of 'popup.dart';

// A popover of `width` under (or over, near the bottom) the widget at `context`, named
// `label`, scrolling when taller than its room; on a phone it rises as a sheet. Esc or a
// click outside closes it, and the focus goes back to what opened it.
Future<T?> showPopoverFrom<T>(
  BuildContext context, {
  required String label,
  required WidgetBuilder builder,
  double width = 360,
}) {
  if (isPhone(context)) {
    return showSheet<T>(
      context,
      (context) => _Dismissable(
        child: Semantics(
          scopesRoute: true,
          namesRoute: true,
          explicitChildNodes: true,
          label: label,
          child: SafeArea(
            child: Padding(
              padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
              child: SingleChildScrollView(
                padding: const EdgeInsets.fromLTRB(Space.lg, Space.md, Space.lg, Space.lg),
                child: builder(context),
              ),
            ),
          ),
        ),
      ),
    );
  }
  final overlay = Overlay.of(context).context.findRenderObject()! as RenderBox;
  final box = context.findRenderObject()! as RenderBox;
  final anchor = box.localToGlobal(Offset.zero, ancestor: overlay) & box.size;
  return _pop<T>(
    context,
    label: 'Close',
    backdrop: Palette.clear,
    // The popover pops itself, as only it knows which way it opens.
    transition: (_, _, _, child) => child,
    builder: (context) =>
        _Popover(anchor: anchor, label: label, width: width, child: builder(context)),
  );
}

// Esc closes the route `child` is in.
class _Dismissable extends StatelessWidget {
  const _Dismissable({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {const SingleActivator(LogicalKeyboardKey.escape): () => Navigator.of(context).pop()},
    child: FocusScope(autofocus: true, child: child),
  );
}

class _Popover extends StatelessWidget {
  const _Popover({
    required this.anchor,
    required this.label,
    required this.width,
    required this.child,
  });

  final Rect anchor;
  final String label;
  final double width;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final size = MediaQuery.sizeOf(context);
    final padding = MediaQuery.paddingOf(context);
    final fits = math.min(width, size.width - 2 * Space.sm);
    final left = anchor.left.clamp(
      Space.sm,
      math.max<double>(Space.sm, size.width - fits - Space.sm),
    );
    final below = anchor.bottom + 4 < size.height * 0.6;
    final room =
        (below ? size.height - anchor.bottom - padding.bottom : anchor.top - padding.top) -
        4 -
        Space.sm;
    return Stack(
      children: [
        Positioned(
          left: left,
          top: below ? anchor.bottom + 4 : null,
          bottom: below ? null : size.height - anchor.top + 4,
          width: fits,
          child: PopIn(
            progress: ModalRoute.of(context)!.animation!,
            origin: Alignment(-1, below ? -1 : 1),
            towards: below ? 1 : -1,
            child: _Dismissable(
              child: Semantics(
                scopesRoute: true,
                namesRoute: true,
                explicitChildNodes: true,
                label: label,
                child: Container(
                  constraints: BoxConstraints(maxHeight: room),
                  decoration: BoxDecoration(
                    color: palette.raised,
                    borderRadius: BorderRadius.circular(Space.radius + 2),
                    border: Border.all(color: palette.border),
                    boxShadow: Elevation.raised(palette),
                  ),
                  // A dialog route has no Material of its own; text needs one.
                  child: Material(
                    type: MaterialType.transparency,
                    child: SingleChildScrollView(
                      padding: const EdgeInsets.all(Space.lg),
                      child: child,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
