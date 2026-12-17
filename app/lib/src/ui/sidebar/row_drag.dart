part of 'tree_row.dart';

// A page being dragged in the sidebar.
@immutable
class DraggedPage {
  const DraggedPage(this.path);

  final String path;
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
