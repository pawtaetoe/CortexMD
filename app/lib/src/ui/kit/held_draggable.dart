// Something that drags. A mouse lifts it at once; on touch it lifts after a long press, so
// a swipe that starts on it scrolls instead.
import 'package:flutter/gestures.dart' show kTouchSlop;
import 'package:flutter/widgets.dart';

import '../layout.dart';

class HeldDraggable<T extends Object> extends StatefulWidget {
  const HeldDraggable({
    super.key,
    required this.data,
    required this.feedback,
    required this.child,
    this.childWhenDragging,
    this.axis,
    this.affinity,
    this.dragAnchorStrategy = childDragAnchorStrategy,
    this.onDragStarted,
    this.onDragUpdate,
    this.onDragEnd,
    this.onHeld,
  });

  final T data;
  final Widget feedback;
  final Widget child;
  final Widget? childWhenDragging;
  final Axis? axis;
  // For a mouse only: a long press has already told a drag from a scroll.
  final Axis? affinity;
  final DragAnchorStrategy dragAnchorStrategy;
  final VoidCallback? onDragStarted;
  final DragUpdateCallback? onDragUpdate;
  final DragEndCallback? onDragEnd;
  // On touch, a long press let go without moving.
  final void Function(BuildContext anchor)? onHeld;

  @override
  State<HeldDraggable<T>> createState() => _HeldDraggableState<T>();
}

class _HeldDraggableState<T extends Object> extends State<HeldDraggable<T>> {
  // How far a long press's drag has gone.
  var _travel = 0.0;

  void _started() {
    _travel = 0;
    widget.onDragStarted?.call();
  }

  void _updated(DragUpdateDetails details) {
    _travel += details.delta.distance;
    widget.onDragUpdate?.call(details);
  }

  void _ended(DraggableDetails details) {
    widget.onDragEnd?.call(details);
    if (!details.wasAccepted && _travel < kTouchSlop && mounted) widget.onHeld?.call(context);
  }

  @override
  Widget build(BuildContext context) => isTouch(context)
      ? LongPressDraggable<T>(
          data: widget.data,
          feedback: widget.feedback,
          childWhenDragging: widget.childWhenDragging,
          axis: widget.axis,
          dragAnchorStrategy: widget.dragAnchorStrategy,
          onDragStarted: _started,
          onDragUpdate: _updated,
          onDragEnd: _ended,
          child: widget.child,
        )
      : Draggable<T>(
          data: widget.data,
          feedback: widget.feedback,
          childWhenDragging: widget.childWhenDragging,
          axis: widget.axis,
          affinity: widget.affinity,
          dragAnchorStrategy: widget.dragAnchorStrategy,
          onDragStarted: widget.onDragStarted,
          onDragUpdate: widget.onDragUpdate,
          onDragEnd: widget.onDragEnd,
          child: widget.child,
        );
}
