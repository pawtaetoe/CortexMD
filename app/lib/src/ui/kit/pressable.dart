// A quiet button: a soft fill on hover and press that eases in over 120 ms, an instant
// focus ring, Enter and Space from the keyboard, and a button for screen readers. A small one
// takes a larger hit area (24 px on a computer, a finger's on a phone) with transparent
// padding, so the fill and ring keep their size.
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../layout.dart';
import 'motion.dart';
import 'tokens.dart';

class Pressable extends StatefulWidget {
  const Pressable({
    super.key,
    required this.onPressed,
    required this.child,
    this.label,
    this.selected = false,
    this.lifted = false,
    this.fill,
    this.hoverFill,
    this.padding = const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.tight),
    this.radius = Space.radius,
    this.focusNode,
    this.onMiddleClick,
    this.growHit = true,
    this.ringOutside = false,
    this.cursor = SystemMouseCursors.click,
  });

  final VoidCallback? onPressed;
  final Widget child;
  // What screen readers say when the child shows no text.
  final String? label;
  final bool selected;
  // Selected, it lies on the desk as a sheet of paper rather than taking a tint.
  final bool lifted;
  // The resting fill; none by default.
  final Color? fill;
  // The fill under the pointer; the soft hover fill by default.
  final Color? hoverFill;
  final EdgeInsets padding;
  final double radius;
  final FocusNode? focusNode;
  final VoidCallback? onMiddleClick;
  // Whether a small button takes the larger hit area; off for packed ones, like a month's chips.
  final bool growHit;
  // Rings around the child, for one too small to hold the ring.
  final bool ringOutside;
  // The pointer over it; the text one where a press starts typing in place.
  final MouseCursor cursor;

  @override
  State<Pressable> createState() => _PressableState();
}

// Marks what it holds as lying on a surface the soft hover fill can't be told from, such as a
// row that is lit itself. Buttons in it take the deeper fill under the pointer.
class TintedSurface extends InheritedWidget {
  const TintedSurface({super.key, this.tinted = true, required super.child});

  final bool tinted;

  static bool of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<TintedSurface>()?.tinted ?? false;

  @override
  bool updateShouldNotify(TintedSurface old) => old.tinted != tinted;
}

class _PressableState extends State<Pressable> {
  var _hovered = false;
  var _focused = false;

  late final _actions = <Type, Action<Intent>>{
    ActivateIntent: CallbackAction<ActivateIntent>(onInvoke: (_) => widget.onPressed?.call()),
  };

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final sheet = widget.selected && widget.lifted;
    final tinted = TintedSurface.of(context);
    final soft = tinted ? palette.selected : palette.hover;
    final over = widget.hoverFill ?? soft;
    final fill = sheet
        ? palette.lifted
        : widget.selected
        ? palette.selected
        : _hovered && widget.onPressed != null
        ? over
        // Clear in the hover's own hue, so a fade between them passes through no other.
        : widget.fill ?? (over.a == 0 ? soft : over).withAlpha(0);
    return Semantics(
      button: true,
      enabled: widget.onPressed != null,
      selected: widget.selected,
      label: widget.label,
      // Focusable even when off, so the keyboard finds it; it does nothing then.
      child: FocusableActionDetector(
        focusNode: widget.focusNode,
        actions: _actions,
        shortcuts: const {
          SingleActivator(LogicalKeyboardKey.enter): ActivateIntent(),
          SingleActivator(LogicalKeyboardKey.space): ActivateIntent(),
        },
        mouseCursor: widget.onPressed == null ? MouseCursor.defer : widget.cursor,
        onShowHoverHighlight: (hovered) => setState(() => _hovered = hovered),
        onShowFocusHighlight: (focused) => setState(() => _focused = focused),
        child: Listener(
          onPointerDown: (event) {
            if (event.buttons == kMiddleMouseButton) widget.onMiddleClick?.call();
          },
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: widget.onPressed,
            child: _MinHit(
              minSize: widget.growHit ? minHit(context) : 0,
              // The ring shows at once; only the fill eases.
              child: CustomPaint(
                foregroundPainter: _focused
                    ? _FocusRing(palette, widget.radius, outside: widget.ringOutside)
                    : null,
                child: AnimatedContainer(
                  duration: Motion.colour,
                  curve: Motion.curve,
                  padding: widget.padding,
                  decoration: BoxDecoration(
                    color: fill,
                    borderRadius: BorderRadius.circular(widget.radius),
                    boxShadow: sheet ? Elevation.lift(palette) : null,
                  ),
                  // A button inside it is under the pointer only while this one is lit too.
                  child: TintedSurface(
                    tinted: !widget.selected && (over.a > 0 || tinted),
                    child: widget.child,
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

// The focus ring, drawn over the button's edge with a gap of the panel's colour inside it, so
// it shows on a fill of any colour, the ring's own too. Drawn inside, no scroll view cuts it.
class _FocusRing extends CustomPainter {
  const _FocusRing(this.palette, this.radius, {required this.outside});

  final Palette palette;
  final double radius;
  final bool outside;

  static const _ring = 2.0;
  static const _gap = 2.0;

  @override
  void paint(Canvas canvas, Size size) {
    final own = RRect.fromRectAndRadius(Offset.zero & size, Radius.circular(radius));
    final edge = outside ? own.inflate(_ring + _gap) : own;
    final inner = edge.deflate(_ring);
    canvas.drawDRRect(edge, inner, Paint()..color = palette.focus);
    // Outside, the surface behind is the gap.
    if (!outside) {
      canvas.drawDRRect(inner, own.deflate(_ring + _gap), Paint()..color = palette.raised);
    }
  }

  // Shows only; the button under it takes the press.
  @override
  bool hitTest(Offset position) => false;

  @override
  bool shouldRepaint(_FocusRing old) =>
      old.palette != palette || old.radius != radius || old.outside != outside;
}

// Grows to at least `minSize` square when its child is smaller, keeping the child centred.
// The child gets the parent's constraints as they are, so one that fills still fills.
class _MinHit extends SingleChildRenderObjectWidget {
  const _MinHit({required this.minSize, required super.child});

  final double minSize;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderMinHit(minSize);

  @override
  void updateRenderObject(BuildContext context, _RenderMinHit renderObject) =>
      renderObject.minSize = minSize;
}

class _RenderMinHit extends RenderShiftedBox {
  _RenderMinHit(this._minSize) : super(null);

  double _minSize;

  set minSize(double value) {
    if (value == _minSize) return;
    _minSize = value;
    markNeedsLayout();
  }

  Size _grown(Size child, BoxConstraints constraints) => constraints.constrain(
    Size(math.max(child.width, _minSize), math.max(child.height, _minSize)),
  );

  @override
  double computeMinIntrinsicWidth(double height) =>
      math.max(super.computeMinIntrinsicWidth(height), _minSize);

  @override
  double computeMaxIntrinsicWidth(double height) =>
      math.max(super.computeMaxIntrinsicWidth(height), _minSize);

  @override
  double computeMinIntrinsicHeight(double width) =>
      math.max(super.computeMinIntrinsicHeight(width), _minSize);

  @override
  double computeMaxIntrinsicHeight(double width) =>
      math.max(super.computeMaxIntrinsicHeight(width), _minSize);

  @override
  Size computeDryLayout(BoxConstraints constraints) =>
      _grown(child!.getDryLayout(constraints), constraints);

  @override
  void performLayout() {
    final child = this.child!;
    child.layout(constraints, parentUsesSize: true);
    size = _grown(child.size, constraints);
    final spare = size - child.size as Offset;
    (child.parentData! as BoxParentData).offset = Alignment.center.alongOffset(spare);
  }
}
