// Progress: a spinning arc for something of unknown length, and a bar that fills as work is
// done, or slides while the total is unknown. Under reduced motion the arc and the bar's
// slider stand still, and the fill follows its value at once. With no `label` a screen reader
// skips it, for use beside words that already say what is going on.
import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import 'motion.dart';
import 'tokens.dart';

class AppProgress extends StatelessWidget {
  const AppProgress.spinner({super.key, this.size = 16, this.color, this.label})
    : value = null,
      track = null,
      _bar = false;

  // `value` runs 0 to 1; null slides a segment along the bar.
  const AppProgress.bar({super.key, this.value, this.color, this.track, this.size = 4, this.label})
    : _bar = true;

  // The spinner's width and height, or the bar's height.
  final double size;
  final double? value;
  // The arc or fill; the accent for a bar and the muted ink for a spinner by default.
  final Color? color;
  // The bar's empty part.
  final Color? track;
  final String? label;
  final bool _bar;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final Widget shape = _bar
        ? _Bar(
            value: value,
            fill: color ?? palette.accent,
            // Code fill is the dark Raised colour, so no track would show on a card.
            track: track ?? palette.outline,
            height: size,
          )
        : _Spinner(size: size, colour: color ?? palette.muted);
    if (label == null) return ExcludeSemantics(child: shape);
    final done = value;
    return Semantics(
      label: label,
      value: _bar && done != null ? '${(done * 100).round()}%' : null,
      child: ExcludeSemantics(child: shape),
    );
  }
}

class _Spinner extends StatefulWidget {
  const _Spinner({required this.size, required this.colour});

  final double size;
  final Color colour;

  @override
  State<_Spinner> createState() => _SpinnerState();
}

class _SpinnerState extends State<_Spinner> with SingleTickerProviderStateMixin {
  late final _turn = AnimationController(vsync: this, duration: const Duration(seconds: 1));

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (Motion.reduced(context)) {
      _turn.stop();
    } else if (!_turn.isAnimating) {
      _turn.repeat();
    }
  }

  @override
  void dispose() {
    _turn.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: widget.size,
    child: RepaintBoundary(
      child: AnimatedBuilder(
        animation: _turn,
        builder: (context, _) => CustomPaint(
          painter: _Arc(turn: _turn.value, colour: widget.colour),
        ),
      ),
    ),
  );
}

// Three quarters of a ring, turned by `turn` of a full circle.
class _Arc extends CustomPainter {
  const _Arc({required this.turn, required this.colour});

  final double turn;
  final Color colour;

  @override
  void paint(Canvas canvas, Size size) {
    final stroke = math.max(2.0, size.width / 8);
    final box = (Offset.zero & size).deflate(stroke / 2);
    canvas.drawArc(
      box,
      turn * 2 * math.pi,
      1.5 * math.pi,
      false,
      Paint()
        ..color = colour
        ..style = PaintingStyle.stroke
        ..strokeWidth = stroke
        ..strokeCap = StrokeCap.round,
    );
  }

  @override
  bool shouldRepaint(_Arc old) => old.turn != turn || old.colour != colour;
}

class _Bar extends StatefulWidget {
  const _Bar({required this.value, required this.fill, required this.track, required this.height});

  final double? value;
  final Color fill;
  final Color track;
  final double height;

  @override
  State<_Bar> createState() => _BarState();
}

class _BarState extends State<_Bar> with SingleTickerProviderStateMixin {
  // The segment's share of the bar while the length is unknown.
  static const _segment = 0.35;

  late final _slide = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 1400),
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(_Bar old) {
    super.didUpdateWidget(old);
    _sync();
  }

  void _sync() {
    if (widget.value != null || Motion.reduced(context)) {
      _slide.stop();
    } else if (!_slide.isAnimating) {
      _slide.repeat();
    }
  }

  @override
  void dispose() {
    _slide.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final value = widget.value;
    final part = DecoratedBox(
      decoration: BoxDecoration(
        color: widget.fill,
        borderRadius: BorderRadius.circular(widget.height / 2),
      ),
      // Childless, it would be 0 high under the bar's loose height.
      child: const SizedBox.expand(),
    );
    return ClipRRect(
      borderRadius: BorderRadius.circular(widget.height / 2),
      child: Container(
        height: widget.height,
        color: widget.track,
        alignment: Alignment.centerLeft,
        child: value != null
            ? TweenAnimationBuilder<double>(
                tween: Tween(end: value.clamp(0.0, 1.0)),
                duration: Motion.switchFor(context),
                curve: Motion.curve,
                builder: (context, filled, child) =>
                    FractionallySizedBox(widthFactor: filled, child: child),
                child: part,
              )
            : LayoutBuilder(
                builder: (context, box) => AnimatedBuilder(
                  animation: _slide,
                  // Still, the segment rests in the middle.
                  builder: (context, child) => Transform.translate(
                    offset: Offset(
                      box.maxWidth *
                          (Motion.reduced(context)
                              ? (1 - _segment) / 2
                              : _slide.value * (1 + _segment) - _segment),
                      0,
                    ),
                    child: child,
                  ),
                  child: SizedBox(width: box.maxWidth * _segment, child: part),
                ),
              ),
      ),
    );
  }
}
