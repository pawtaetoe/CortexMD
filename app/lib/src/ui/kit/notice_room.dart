// Room the notices leave at the window's bottom for what sits there: a phone's bottom bar, a
// sheet's foot. Each such widget is a `NoticeRoom` that says how tall it is; the notices rise
// above the tallest.
import 'dart:math' as math;

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

// Who asked for room and how much; one per window, held by the `NoticeHost`.
class NoticeRooms {
  final _heights = <Object, double>{};
  // The tallest asked for, in pixels up from the window's bottom.
  final lift = ValueNotifier<double>(0);

  var _disposed = false;

  void set(Object owner, double height) {
    _heights[owner] = height;
    _publish();
  }

  // Called as a widget goes, mid-teardown, so the notices hear of it after the frame.
  void clear(Object owner) {
    if (_heights.remove(owner) == null) return;
    final scheduler = SchedulerBinding.instance;
    scheduler.addPostFrameCallback((_) => _publish());
    scheduler.ensureVisualUpdate();
  }

  void _publish() {
    if (!_disposed) lift.value = _heights.values.fold(0, math.max);
  }

  void dispose() {
    _disposed = true;
    lift.dispose();
  }
}

class NoticeRoomsScope extends InheritedWidget {
  const NoticeRoomsScope({super.key, required this.rooms, required super.child});

  final NoticeRooms rooms;

  static NoticeRooms? maybeOf(BuildContext context) =>
      context.getInheritedWidgetOfExactType<NoticeRoomsScope>()?.rooms;

  @override
  bool updateShouldNotify(NoticeRoomsScope old) => rooms != old.rooms;
}

// Keeps the notices above `child` for as long as it shows: above its own height, or above
// `height` when it fills more than it uses, as a phone's full-screen panel does.
class NoticeRoom extends StatefulWidget {
  const NoticeRoom({super.key, this.height, required this.child});

  final double? height;
  final Widget child;

  @override
  State<NoticeRoom> createState() => _NoticeRoomState();
}

class _NoticeRoomState extends State<NoticeRoom> {
  NoticeRooms? _rooms;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final rooms = NoticeRoomsScope.maybeOf(context);
    if (rooms != _rooms) {
      _rooms?.clear(this);
      _rooms = rooms;
    }
    _report();
  }

  @override
  void didUpdateWidget(NoticeRoom old) {
    super.didUpdateWidget(old);
    if (widget.height != old.height) _report();
  }

  // After layout, as the size is known then and the notices may not rebuild during it.
  void _report() => SchedulerBinding.instance.addPostFrameCallback((_) => _measure());

  void _measure() {
    if (!mounted) return;
    final height = widget.height ?? (context.size?.height ?? 0);
    _rooms?.set(this, height);
  }

  @override
  void dispose() {
    _rooms?.clear(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (widget.height != null) return widget.child;
    return NotificationListener<SizeChangedLayoutNotification>(
      onNotification: (_) {
        _report();
        return true;
      },
      child: SizeChangedLayoutNotifier(child: widget.child),
    );
  }
}
