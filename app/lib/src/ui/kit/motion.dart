// Look & Motion (docs/03 §4): things that move do so on a critically damped spring, by
// transform only, never by size; views crossfade; colours ease. Under reduced motion nothing
// moves, and only short fades stay.
import 'package:flutter/physics.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

abstract final class Motion {
  // A view change: opacity only, ease-out.
  static const view = Duration(milliseconds: 150);
  // Menus and popups opening, and their backdrops.
  static const overlay = Duration(milliseconds: 120);
  // Hover and press colour changes.
  static const colour = Duration(milliseconds: 120);
  // A scroll that brings a tab or row into view, as long as a FLIP slide.
  static const reveal = Duration(milliseconds: 180);
  // How long a pointer rests on something before it acts, as a folder unfolding under a drag.
  static const hoverIntent = Duration(milliseconds: 600);
  static const curve = Curves.easeOut;
  // Moves: critically damped, so nothing bounces; settles in about a quarter second.
  static final spring = SpringDescription.withDampingRatio(mass: 1, stiffness: 380);
  // Menus, popovers and panels popping open: a little stiffer, still without bounce.
  static final popSpring = SpringDescription.withDampingRatio(mass: 1, stiffness: 420);
  // A popping thing grows from this scale and travels this far toward where it opens.
  static const popScale = 0.95;
  static const popShift = 6.0;

  // Whether the platform asks for less motion.
  static bool reduced(BuildContext context) => MediaQuery.disableAnimationsOf(context);

  // A pop's progress from `from` to `to`, carrying the speed it already has.
  static Simulation pop(double from, double to, double velocity) =>
      SpringSimulation(popSpring, from, to, velocity, snapToEnd: true);

  // A pop's opacity settles before its scale does.
  static double popOpacity(double t) => (t / 0.6).clamp(0.0, 1.0);

  // A pop's transform at progress `t`, about the point it grows from: grown and shifted
  // `towards` (+1 down, -1 up, 0 not at all).
  static Matrix4 popTransform(double t, double towards) {
    final scale = popScale + (1 - popScale) * t;
    return Matrix4.translationValues(0, -towards * popShift * (1 - t), 0)
      ..scaleByDouble(scale, scale, 1, 1);
  }

  // A tab or page switch: instant under reduced motion (docs/03 §4 item 10).
  static Duration switchFor(BuildContext context) => reduced(context) ? Duration.zero : view;

  // A hover, press or highlight's colour change: instant under reduced motion.
  static Duration colourFor(BuildContext context) => reduced(context) ? Duration.zero : colour;
}

// Marks the frame being built as one whose layout change should slide, not jump: a
// `FlipColumn` laid out in it slides its moved children from where they were.
abstract final class LayoutMotion {
  static var _armed = false;

  static bool get armed => _armed;

  static void arm() {
    if (_armed) return;
    _armed = true;
    SchedulerBinding.instance.addPostFrameCallback((_) => _armed = false);
  }
}

// A menu, popover or panel popping open as `progress` runs 0 to 1: grown from `origin`,
// shifted `towards` where it opens, its opacity settling first. A fade alone under reduced
// motion.
class PopIn extends StatelessWidget {
  const PopIn({
    super.key,
    required this.progress,
    required this.origin,
    this.towards = 0,
    required this.child,
  });

  final Animation<double> progress;
  final Alignment origin;
  final double towards;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final reduced = Motion.reduced(context);
    return AnimatedBuilder(
      animation: progress,
      child: child,
      builder: (context, child) {
        final t = progress.value;
        final faded = Opacity(opacity: Motion.popOpacity(t), child: child);
        if (reduced) return faded;
        return Transform(
          alignment: origin,
          transform: Motion.popTransform(t, towards),
          child: faded,
        );
      },
    );
  }
}

// A section body that opens and closes. Opening, it takes its full size at once and fades
// in, and a `FlipColumn` around it slides what follows down; closing, it goes at once.
class Reveal extends StatefulWidget {
  const Reveal({super.key, required this.open, required this.child});

  final bool open;
  final Widget child;

  @override
  State<Reveal> createState() => _RevealState();
}

class _RevealState extends State<Reveal> with SingleTickerProviderStateMixin {
  late final _fade = AnimationController(vsync: this, duration: Motion.overlay, value: 1);

  @override
  void didUpdateWidget(Reveal old) {
    super.didUpdateWidget(old);
    if (widget.open && !old.open) {
      LayoutMotion.arm();
      _fade.forward(from: 0);
    }
  }

  @override
  void dispose() {
    _fade.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (!widget.open) return const SizedBox(width: double.infinity);
    return FadeTransition(opacity: _fade, child: widget.child);
  }
}
