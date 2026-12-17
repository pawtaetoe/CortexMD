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
        child: _namedRoute(
          label,
          SafeArea(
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
  final anchor = _anchorOf(context);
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
    final place = _Placement(
      context,
      anchor: anchor,
      width: math.min(width, MediaQuery.sizeOf(context).width - 2 * Space.sm),
      left: anchor.left,
    );
    return place.place(
      context,
      originX: -1,
      child: _Dismissable(
        child: _namedRoute(
          label,
          Container(
            constraints: BoxConstraints(maxHeight: place.room),
            decoration: BoxDecoration(
              color: palette.raised,
              borderRadius: BorderRadius.circular(Space.radius + 2),
              border: Border.all(color: palette.border),
              boxShadow: Elevation.raised(palette),
            ),
            // A dialog route has no Material of its own; text needs one.
            child: Material(
              type: MaterialType.transparency,
              child: SingleChildScrollView(padding: const EdgeInsets.all(Space.lg), child: child),
            ),
          ),
        ),
      ),
    );
  }
}
