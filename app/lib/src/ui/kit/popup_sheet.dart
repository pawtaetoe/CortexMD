part of 'popup.dart';

// A sheet rising from the bottom of a phone, dragged down to close. It follows the finger,
// and opens, closes and settles back on `Motion.popSpring` with the speed it is let go at;
// a drag takes it over mid-way. Material's own timing under reduced motion.
Future<T?> showSheet<T>(BuildContext context, WidgetBuilder builder) {
  final navigator = Navigator.of(context);
  final localizations = MaterialLocalizations.of(context);
  final reduced = Motion.reduced(context);
  final guard = GlobalKey<_TypedGuardState>();
  return _returningFocus(
    () => navigator.push(
      _SheetRoute<T>(
        guard: guard,
        // The notices rise above the sheet, so they never cover its buttons.
        builder: (context) => _TypedGuard(
          key: guard,
          child: NoticeRoom(child: Builder(builder: builder)),
        ),
        capturedThemes: InheritedTheme.capture(from: context, to: navigator.context),
        isScrollControlled: true,
        barrierLabel: localizations.scrimLabel,
        barrierOnTapHint: localizations.scrimOnTapHint(localizations.bottomSheetLabel),
        backgroundColor: Palette.of(context).raised,
        shape: RoundedRectangleBorder(
          borderRadius: const BorderRadius.vertical(top: Radius.circular(Space.radiusLg)),
          side: BorderSide(color: Palette.of(context).border),
        ),
        modalBarrierColor: Theme.of(context).bottomSheetTheme.modalBarrierColor,
        transitionAnimationController: reduced ? null : _SheetMotion(vsync: navigator),
        // Uncurved, so the sheet sits where the spring has it.
        sheetAnimationStyle: reduced
            ? null
            : const AnimationStyle(curve: Curves.linear, reverseCurve: Curves.linear),
      ),
    ),
  );
}

class _SheetRoute<T> extends ModalBottomSheetRoute<T> {
  _SheetRoute({
    required this.guard,
    required super.builder,
    super.capturedThemes,
    required super.isScrollControlled,
    super.barrierLabel,
    super.barrierOnTapHint,
    super.backgroundColor,
    super.shape,
    super.modalBarrierColor,
    super.transitionAnimationController,
    super.sheetAnimationStyle,
  });

  final GlobalKey<_TypedGuardState> guard;

  // Dragged down, a sheet pops without asking as Back does, partly closed by then. One with
  // typed words rises again under the question.
  @override
  bool didPop(T? result) {
    final typing = guard.currentState;
    if (controller!.value < 1 && (typing?.holdsTyped ?? false)) {
      controller!.forward();
      // The navigator takes no new route until this pop is over.
      scheduleMicrotask(typing!.close);
      return false;
    }
    return super.didPop(result);
  }

  @override
  AnimationController createAnimationController() {
    final controller = super.createAnimationController();
    // Made for this route alone, so it goes with it.
    willDisposeAnimationController = true;
    return controller;
  }
}

// A sheet's progress, from 0 (hidden) to 1 (open), in sheet heights. Every move the sheet
// asks for, a flick included, runs on `Motion.pop` from the speed it has.
class _SheetMotion extends AnimationController {
  _SheetMotion({required super.vsync}) : super(duration: Motion.overlay);

  // Backwards to 0, so the route sees the sheet dismissed when it lands there.
  TickerFuture _to(double target, [double? speed]) {
    final spring = Motion.pop(value, target, speed ?? velocity);
    return target == 0 ? animateBackWith(spring) : animateWith(spring);
  }

  @override
  TickerFuture forward({double? from}) {
    if (from != null) value = from;
    return _to(1);
  }

  @override
  TickerFuture reverse({double? from}) {
    if (from != null) value = from;
    return _to(0);
  }

  @override
  TickerFuture fling({
    double velocity = 1.0,
    SpringDescription? springDescription,
    AnimationBehavior? animationBehavior,
  }) => _to(velocity < 0 ? 0 : 1, velocity);
}
