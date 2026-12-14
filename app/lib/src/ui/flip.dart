// FLIP moves (docs/03 §4, Smooth Interaction): a row or tab that moved slides from where it
// showed to its new place, by transform only, on `Motion.spring`; one new to the list fades
// in over 120 ms. A newer move starts from where it shows and keeps its speed. The slide
// starts in the frame of the change, so the row never shows a frame at its new place first.
// Under reduced motion rows jump, and new rows still fade in. Its controllers are made on
// the first move, so the many rows that never move cost no tickers.
import 'package:flutter/physics.dart';
import 'package:flutter/widgets.dart';

import 'motion.dart';

class FlipSlide extends StatefulWidget {
  const FlipSlide({
    super.key,
    required this.generation,
    required this.child,
    this.from = Offset.zero,
    this.fadeIn = false,
  });

  // Bumped once per change, so a slide plays once, not on every rebuild.
  final int generation;
  // Where the child showed before the change, relative to where it is now, in pixels.
  final Offset from;
  final bool fadeIn;
  final Widget child;

  @override
  State<FlipSlide> createState() => _FlipSlideState();
}

class _FlipSlideState extends State<FlipSlide> with TickerProviderStateMixin {
  // How much of `_start` is still left to travel: 1 at a change, 0 once settled.
  AnimationController? _move;
  AnimationController? _fade;
  var _start = Offset.zero;

  @override
  void initState() {
    super.initState();
    // Both start now, so a new child's first frame neither shows it whole nor in place.
    if (widget.fadeIn) _fadeIn();
    if (widget.from != Offset.zero) _slide(widget.from);
  }

  @override
  void didUpdateWidget(FlipSlide old) {
    super.didUpdateWidget(old);
    if (widget.generation == old.generation) return;
    if (widget.from != Offset.zero) _slide(widget.from);
    if (widget.fadeIn) _fadeIn();
  }

  void _fadeIn() => (_fade ??= AnimationController(
    vsync: this,
    duration: Motion.overlay,
  )..addListener(_tick)).forward(from: 0);

  Offset get _shown => _move?.isAnimating ?? false ? _start * _move!.value : Offset.zero;

  void _slide(Offset from) {
    final move = _move ??= AnimationController.unbounded(vsync: this)..addListener(_tick);
    final next = from + _shown;
    // The speed it shows now, carried along the new path.
    final speed = move.isAnimating ? _start * move.velocity : Offset.zero;
    final length = next.distanceSquared;
    _start = next;
    if (length == 0) {
      move.stop();
      return;
    }
    final along = (speed.dx * next.dx + speed.dy * next.dy) / length;
    move.animateWith(SpringSimulation(Motion.spring, 1, 0, along));
  }

  void _tick() => setState(() {});

  @override
  void dispose() {
    _move?.dispose();
    _fade?.dispose();
    super.dispose();
  }

  // One shape whatever plays, so the child is never mounted afresh.
  @override
  Widget build(BuildContext context) => Transform.translate(
    offset: Motion.reduced(context) ? Offset.zero : _shown,
    child: Opacity(opacity: _fade?.value ?? 1, child: widget.child),
  );
}
