// A Column whose children slide, by transform on `Motion.spring`, from where a layout change
// left them, when that change was marked with `LayoutMotion.arm` (a `Reveal` opening).
// Other layout changes, such as a window resize, just move them. Nothing is laid out again
// while they slide; only paint moves.
import 'package:flutter/physics.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import 'motion.dart';

class FlipColumn extends Flex {
  const FlipColumn({super.key, super.mainAxisSize, super.crossAxisAlignment, super.children})
    : super(direction: Axis.vertical);

  @override
  RenderFlex createRenderObject(BuildContext context) => _RenderFlipColumn(
    direction: direction,
    mainAxisSize: mainAxisSize,
    crossAxisAlignment: crossAxisAlignment,
    textDirection: getEffectiveTextDirection(context),
    reduced: Motion.reduced(context),
  );

  @override
  void updateRenderObject(BuildContext context, RenderFlex renderObject) {
    super.updateRenderObject(context, renderObject);
    (renderObject as _RenderFlipColumn).reduced = Motion.reduced(context);
  }
}

// One child's slide: how far above its place it started, and when.
class _Slide {
  _Slide(this.from, this.began, double speed)
    : _spring = SpringSimulation(Motion.spring, 1, 0, speed);

  final double from;
  final Duration began;
  final SpringSimulation _spring;

  double _seconds(Duration now) => (now - began).inMicroseconds / Duration.microsecondsPerSecond;

  double shownAt(Duration now) => from * _spring.x(_seconds(now));

  double speedAt(Duration now) => from * _spring.dx(_seconds(now));

  bool doneAt(Duration now) => _spring.isDone(_seconds(now));
}

class _RenderFlipColumn extends RenderFlex {
  _RenderFlipColumn({
    required super.direction,
    required super.mainAxisSize,
    required super.crossAxisAlignment,
    required super.textDirection,
    required this.reduced,
  });

  bool reduced;
  final _slides = <RenderBox, _Slide>{};
  final _was = <RenderBox, double>{};
  Ticker? _ticker;
  var _now = Duration.zero;

  @override
  void performLayout() {
    super.performLayout();
    final animate = LayoutMotion.armed && !reduced;
    var child = firstChild;
    final seen = <RenderBox>{};
    while (child != null) {
      final top = (child.parentData! as FlexParentData).offset.dy;
      final was = _was[child];
      if (animate && was != null && was != top) _retarget(child, was - top);
      _was[child] = top;
      seen.add(child);
      child = childAfter(child);
    }
    _was.removeWhere((box, _) => !seen.contains(box));
    _slides.removeWhere((box, _) => !seen.contains(box));
  }

  // From where it shows now, keeping the speed it moves at.
  void _retarget(RenderBox child, double moved) {
    final ticker = _ticker ??= Ticker(_tick);
    // A stopped ticker counts from zero again when it starts.
    if (!ticker.isActive) _now = Duration.zero;
    final running = _slides[child];
    final shown = moved + (running?.shownAt(_now) ?? 0);
    if (shown == 0) {
      _slides.remove(child);
      return;
    }
    _slides[child] = _Slide(shown, _now, (running?.speedAt(_now) ?? 0) / shown);
    if (!ticker.isActive) ticker.start();
  }

  void _tick(Duration elapsed) {
    _now = elapsed;
    _slides.removeWhere((_, slide) => slide.doneAt(elapsed));
    if (_slides.isEmpty) _ticker!.stop();
    markNeedsPaint();
  }

  double _shiftOf(RenderBox child) => _slides[child]?.shownAt(_now) ?? 0;

  @override
  void paint(PaintingContext context, Offset offset) {
    if (_slides.isEmpty) return super.paint(context, offset);
    var child = firstChild;
    while (child != null) {
      final data = child.parentData! as FlexParentData;
      context.paintChild(child, offset + data.offset + Offset(0, _shiftOf(child)));
      child = data.nextSibling;
    }
  }

  // Taps and positions follow where a child shows, not its place.
  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) {
    if (_slides.isEmpty) return super.hitTestChildren(result, position: position);
    var child = lastChild;
    while (child != null) {
      final box = child;
      final data = box.parentData! as FlexParentData;
      final hit = result.addWithPaintOffset(
        offset: data.offset + Offset(0, _shiftOf(box)),
        position: position,
        hitTest: (result, local) => box.hitTest(result, position: local),
      );
      if (hit) return true;
      child = data.previousSibling;
    }
    return false;
  }

  @override
  void applyPaintTransform(RenderBox child, Matrix4 transform) {
    super.applyPaintTransform(child, transform);
    transform.translateByDouble(0, _shiftOf(child), 0, 1);
  }

  @override
  void dispose() {
    _ticker?.dispose();
    super.dispose();
  }
}
