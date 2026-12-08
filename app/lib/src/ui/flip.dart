// FLIP moves (docs/03 §4, Smooth Interaction): a row or tab that moved slides from where it
// showed to its new place, by transform only, over 180 ms ease-out; one new to the list fades
// in over 120 ms. A newer move starts from where it shows. Under reduced motion rows jump,
// and new rows still fade in.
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
  late final _move = AnimationController(vsync: this, duration: _slide, value: 1);
  late final _fade = AnimationController(vsync: this, duration: Motion.overlay, value: 1);
  late final _eased = CurvedAnimation(parent: _move, curve: Motion.curve);
  var _start = Offset.zero;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _play());
  }

  @override
  void didUpdateWidget(FlipSlide old) {
    super.didUpdateWidget(old);
    if (widget.generation != old.generation) _play();
  }

  void _play() {
    if (!mounted) return;
    if (widget.from != Offset.zero && !Motion.reduced(context)) {
      // From where it shows now, which a running slide may have left part way.
      _start = widget.from + _start * (1 - _eased.value);
      _move.forward(from: 0);
    }
    if (widget.fadeIn) _fade.forward(from: 0);
  }

  @override
  void dispose() {
    _eased.dispose();
    _move.dispose();
    _fade.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: Listenable.merge([_move, _fade]),
      child: widget.child,
      // One shape whatever plays, so the child is never mounted afresh.
      builder: (context, child) => Transform.translate(
        offset: _move.isCompleted ? Offset.zero : _start * (1 - _eased.value),
        child: FadeTransition(opacity: _fade, child: child),
      ),
    );
  }
}
