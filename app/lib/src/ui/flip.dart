// FLIP moves (docs/03 §4, Smooth Interaction): a row or tab that moved slides from where it
// showed to its new place, by transform only, over 180 ms ease-out; one new to the list fades
// in over 120 ms. A newer move starts from where it shows. Under reduced motion rows jump,
// and new rows still fade in. Its controllers are made on the first move, so the many rows
// that never move cost no tickers.
import 'package:flutter/widgets.dart';

import 'motion.dart';

const _slide = Duration(milliseconds: 180);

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
  AnimationController? _move;
  AnimationController? _fade;
  var _start = Offset.zero;

  @override
  void initState() {
    super.initState();
    if (_wanted) WidgetsBinding.instance.addPostFrameCallback((_) => _play());
  }

  bool get _wanted => widget.from != Offset.zero || widget.fadeIn;

  @override
  void didUpdateWidget(FlipSlide old) {
    super.didUpdateWidget(old);
    if (widget.generation != old.generation && _wanted) _play();
  }

  double get _moved => Motion.curve.transform(_move?.value ?? 1);

  void _play() {
    if (!mounted) return;
    if (widget.from != Offset.zero && !Motion.reduced(context)) {
      // From where it shows now, which a running slide may have left part way.
      _start = widget.from + _start * (1 - _moved);
      (_move ??= AnimationController(
        vsync: this,
        duration: _slide,
      )..addListener(_tick)).forward(from: 0);
    }
    if (widget.fadeIn) {
      (_fade ??= AnimationController(
        vsync: this,
        duration: Motion.overlay,
      )..addListener(_tick)).forward(from: 0);
    }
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
    offset: _move == null || _move!.isCompleted ? Offset.zero : _start * (1 - _moved),
    child: Opacity(opacity: _fade?.value ?? 1, child: widget.child),
  );
}
