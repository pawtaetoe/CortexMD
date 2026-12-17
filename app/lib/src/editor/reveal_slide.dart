// A toggle opening or a heading unfolding (docs/03 §4): the page lays out at once, and the
// rows below the shown lines slide down from where they were, on `Motion.spring`, by paint
// only. The shown lines tell their heights as they lay out, so the rows below know how far
// they moved before the frame paints. A row growing in place (a section in it opening)
// slides the rows below it the same way.
import 'package:flutter/physics.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import '../ui/kit/motion.dart';
import 'line_handle.dart';

class RevealSlide extends ChangeNotifier {
  // How far each shown or grown line pushed the rows below, as it laid out.
  final _heights = <int, double>{};
  Set<int> _shown = const {};
  int? _grown;
  var _grownFrom = 0.0;
  Ticker? _ticker;
  var _left = 0.0;
  SpringSimulation? _spring;

  // How far the rows below show above their place now, in pixels.
  double get shift => _left == 0 ? 0 : -_left * _heights.values.fold(0.0, (a, b) => a + b);

  bool get active => _left != 0;

  // Lines `shown` push the rows below by their heights; a line `grown` from `from` pixels
  // tall pushes them by what it grew.
  void start({Set<int> shown = const {}, int? grown, double from = 0}) {
    _heights.clear();
    _shown = shown;
    _grown = grown;
    _grownFrom = from;
    _spring = SpringSimulation(Motion.spring, 1, 0, 0);
    _left = 1;
    final ticker = _ticker ??= Ticker(_tick);
    if (ticker.isActive) ticker.stop();
    ticker.start();
    // The rows below repaint in this frame, their own layers kept from before.
    notifyListeners();
  }

  // A line's height, as it lays out while the slide plays.
  void laidOut(int lineId, double height) {
    if (!active) return;
    if (_shown.contains(lineId)) {
      _heights[lineId] = height;
    } else if (lineId == _grown) {
      _heights[lineId] = height - _grownFrom;
    }
  }

  void _tick(Duration elapsed) {
    final seconds = elapsed.inMicroseconds / Duration.microsecondsPerSecond;
    final spring = _spring!;
    _left = spring.isDone(seconds) ? 0 : spring.x(seconds);
    if (_left == 0) _ticker!.stop();
    notifyListeners();
  }

  @override
  void dispose() {
    _ticker?.dispose();
    super.dispose();
  }
}

// Around a row: tells a shown line's height, and moves a row below the shown lines by the
// slide.
class RevealShift extends SingleChildRenderObjectWidget {
  const RevealShift({
    super.key,
    required this.slide,
    required this.handle,
    required this.onGrow,
    super.child,
  });

  final RevealSlide slide;
  final LineHandle handle;
  // Starts the slide for this row growing from the height given.
  final void Function(int lineId, double from) onGrow;

  // Call before something inside a row grows (a section opening): the rows below slide
  // down as it takes room. Outside any row it does nothing.
  static void grow(BuildContext context) {
    final row = context.findAncestorRenderObjectOfType<_RenderRevealShift>();
    if (row == null || !row.hasSize || row.reduced) return;
    row.onGrow(row._handle.lineId, row.size.height);
  }

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderRevealShift(slide, handle, onGrow, reduced: Motion.reduced(context));

  @override
  void updateRenderObject(BuildContext context, RenderObject renderObject) =>
      (renderObject as _RenderRevealShift)
        ..reduced = Motion.reduced(context)
        ..onGrow = onGrow;
}

class _RenderRevealShift extends RenderProxyBox {
  _RenderRevealShift(this._slide, this._handle, this.onGrow, {required this.reduced});

  final RevealSlide _slide;
  final LineHandle _handle;
  void Function(int lineId, double from) onGrow;
  bool reduced;

  double get _shift => _handle.below && !reduced ? _slide.shift : 0;

  void _moved() {
    if (_handle.below) markNeedsPaint();
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _slide.addListener(_moved);
  }

  @override
  void detach() {
    _slide.removeListener(_moved);
    super.detach();
  }

  @override
  void performLayout() {
    super.performLayout();
    _slide.laidOut(_handle.lineId, size.height);
  }

  @override
  void paint(PaintingContext context, Offset offset) =>
      super.paint(context, offset + Offset(0, _shift));

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) {
    final shift = Offset(0, _shift);
    return result.addWithPaintOffset(
      offset: shift,
      position: position,
      hitTest: (result, position) => super.hitTestChildren(result, position: position),
    );
  }

  @override
  void applyPaintTransform(RenderBox child, Matrix4 transform) =>
      transform.translateByDouble(0, _shift, 0, 1);
}
