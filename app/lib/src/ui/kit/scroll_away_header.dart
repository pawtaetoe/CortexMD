// A header over a body that scrolls. The header stays while there is room for both; `always`, or
// where there isn't, it scrolls away and the body gets the whole height. On a touch screen a
// swipe on any list in the body moves the header first, then that list. Unlike a
// NestedScrollView, the lists it holds keep their own places, so tabs kept alive, a Board's
// columns and a list beside its open item don't move together. One may sit in another's body.
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import '../layout.dart';

// The least height a body keeps beside its header, in ems of `Font.ui`.
const _leastBodyEms = 12.0;

class ScrollAwayHeader extends StatefulWidget {
  const ScrollAwayHeader({
    super.key,
    required this.header,
    required this.body,
    this.always = false,
  });

  final Widget header;
  // Laid out in a bounded height.
  final Widget body;
  // Whether the header scrolls away even where both fit, as on a phone.
  final bool always;

  // A controller for a list in a body that needs its own, opened at `start`; its owner disposes it.
  static ScrollController listController(BuildContext context, {double start = 0}) =>
      _LinkedController(
        context.getInheritedWidgetOfExactType<_Around>()?.frame,
        initialScrollOffset: start,
      );

  @override
  State<ScrollAwayHeader> createState() => _ScrollAwayHeaderState();
}

class _ScrollAwayHeaderState extends State<ScrollAwayHeader> {
  final _frame = _LinkedController(null);
  // Every list in the body that has no controller of its own, each at its own place.
  late final _lists = _LinkedController(_frame);

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _frame.around = context.dependOnInheritedWidgetOfExactType<_Around>()?.frame;
  }

  @override
  void dispose() {
    _lists.dispose();
    _frame.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final least = ems(context, _leastBodyEms);
    final body = _Around(
      frame: _frame,
      child: PrimaryScrollController(controller: _lists, child: widget.body),
    );
    return CustomScrollView(
      controller: _frame,
      slivers: [
        SliverToBoxAdapter(child: widget.header),
        SliverLayoutBuilder(
          builder: (context, sliver) {
            final whole = sliver.viewportMainAxisExtent;
            final left = whole - sliver.precedingScrollExtent;
            return SliverToBoxAdapter(
              child: SizedBox(height: widget.always || left < least ? whole : left, child: body),
            );
          },
        ),
      ],
    );
  }
}

// The header's scroller, for what is inside the body.
class _Around extends InheritedWidget {
  const _Around({required this.frame, required super.child});

  final _LinkedController frame;

  @override
  bool updateShouldNotify(_Around old) => old.frame != frame;
}

class _LinkedController extends ScrollController {
  _LinkedController(this.around, {super.initialScrollOffset});

  // The header around what this drives.
  _LinkedController? around;

  _LinkedPosition? get _place =>
      hasClients && position.hasContentDimensions ? position as _LinkedPosition : null;

  @override
  ScrollPosition createScrollPosition(
    ScrollPhysics physics,
    ScrollContext context,
    ScrollPosition? oldPosition,
  ) => _LinkedPosition(
    controller: this,
    physics: physics,
    context: context,
    initialPixels: initialScrollOffset,
    oldPosition: oldPosition,
  );
}

// Shares a finger's drag and its fling with the headers around: towards the end the outermost
// header moves first, towards the start the list does.
class _LinkedPosition extends ScrollPositionWithSingleContext {
  _LinkedPosition({
    required this.controller,
    required super.physics,
    required super.context,
    required super.initialPixels,
    super.oldPosition,
  });

  final _LinkedController controller;

  _LinkedPosition? get _header => controller.around?._place;

  double get _behind => math.max(0, pixels - minScrollExtent);

  // How far this and the headers around it can still go.
  double get _onRoom => extentAfter + (_header?._onRoom ?? 0);
  double get _backRoom => _behind + (_header?._backRoom ?? 0);

  // Moves the headers, then this, towards the end by `by`; what is left of it.
  double _on(double by) {
    final left = _header?._on(by) ?? by;
    final own = math.min(left, extentAfter);
    if (own > 0) jumpTo(pixels + own);
    return left - own;
  }

  double _back(double by) {
    final own = math.min(by, _behind);
    if (own > 0) jumpTo(pixels - own);
    return _header?._back(by - own) ?? by - own;
  }

  @override
  void applyUserOffset(double delta) {
    final header = _header;
    // Stretched past its start, it goes back there before the header moves.
    if (header == null || (delta < 0 && pixels < minScrollExtent)) {
      super.applyUserOffset(delta);
      return;
    }
    if (delta < 0) {
      final left = header._on(-delta);
      if (left > 0) super.applyUserOffset(-left);
      return;
    }
    final own = math.min(delta, _behind);
    if (own > 0) super.applyUserOffset(own);
    final left = header._back(delta - own);
    if (left > 0) super.applyUserOffset(left);
  }

  @override
  void goBallistic(double velocity) {
    final header = _header;
    final shared = header == null || outOfRange
        ? 0
        : velocity > 0
        ? header._onRoom
        : velocity < 0
        ? header._backRoom
        : 0;
    // The way to go in one run, from here: the headers' and this list's own.
    final simulation = shared == 0
        ? null
        : physics.createBallisticSimulation(
            FixedScrollMetrics(
              minScrollExtent: -_backRoom,
              maxScrollExtent: _onRoom,
              pixels: 0,
              viewportDimension: viewportDimension,
              axisDirection: axisDirection,
              devicePixelRatio: devicePixelRatio,
            ),
            velocity,
          );
    if (simulation == null) {
      super.goBallistic(velocity);
      return;
    }
    beginActivity(
      _LinkedFling(this, simulation, context.vsync, activity?.shouldIgnorePointer ?? true),
    );
  }

  // A fling's step, shared as a drag is; whether all of it was used.
  bool _fling(double step) {
    if (step > 0) {
      return _take(pixels < minScrollExtent ? step : _header?._on(step) ?? step);
    }
    final own = math.min(-step, _behind);
    final left = _header?._back(-step - own) ?? -step - own;
    return _take(-own) && _take(-left);
  }

  bool _take(double by) => by == 0 || setPixels(pixels + by).abs() < precisionErrorTolerance;
}

class _LinkedFling extends BallisticScrollActivity {
  _LinkedFling(
    _LinkedPosition super.delegate,
    super.simulation,
    super.vsync,
    super.shouldIgnorePointer,
  );

  var _at = 0.0;

  @override
  bool applyMoveTo(double value) {
    final step = value - _at;
    _at = value;
    return (delegate as _LinkedPosition)._fling(step);
  }
}
