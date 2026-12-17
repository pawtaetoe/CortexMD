// Mouse-wheel and trackpad momentum for every list on desktop (docs/03 §4).
// - The wheel: each notch adds to the speed already there, 1:1 when it turns slowly, more,
//   growing quadratically, when it spins fast.
// - A trackpad: the list follows the fingers (Flutter's drag), and their lift carries on.
// Either way the speed decays exponentially, and running past an end stretches the list on
// `Motion.spring` and it springs back. Touch and reduced motion keep Flutter's own scrolling,
// as do a trackpad's scroll events, which only the web sends (with the OS's momentum), and a
// list Flutter's checks would not scroll is left alone.
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/physics.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import 'motion.dart';

// Hands a mouse wheel's turns, and a trackpad's lift, to `WheelMomentum`.
mixin MomentumBinding on GestureBinding {
  final _resolver = _WheelResolver();

  @override
  PointerSignalResolver get pointerSignalResolver => _resolver;

  @override
  void dispatchEvent(PointerEvent event, HitTestResult? hitTestResult) {
    if (event is PointerScrollEvent) _WheelPhysics.seen = null;
    if (event is! PointerPanZoomEndEvent) {
      super.dispatchEvent(event, hitTestResult);
      return;
    }
    // The list the fingers dragged asks its physics for a fling as they lift, which notes it.
    _WheelPhysics.lifting = true;
    try {
      super.dispatchEvent(event, hitTestResult);
    } finally {
      _WheelPhysics.lifting = false;
    }
    final flung = _WheelPhysics.flung;
    _WheelPhysics.flung = null;
    if (flung != null) WheelMomentum.fling(flung.position, flung.velocity);
  }
}

abstract final class WheelMomentum {
  // How long the speed takes to fall to 1/e of itself.
  static const _decay = 0.1;
  // Notches a second the wheel turns at before each notch goes farther.
  static const _slowRate = 12.0;
  static const _maxGain = 5.0;

  static bool get _reduced =>
      WidgetsBinding.instance.platformDispatcher.accessibilityFeatures.disableAnimations;

  // `parent` with the wheel's and the trackpad's momentum, for the app's scroll behaviour.
  static ScrollPhysics physics(ScrollPhysics parent) => _WheelPhysics(parent: parent);

  // Scrolls `position` by a wheel notch of `delta` pixels, turned at `at`.
  static void turn(ScrollPosition position, double delta, Duration at) {
    if (_reduced || position is! ScrollPositionWithSingleContext) {
      position.pointerScroll(delta);
      return;
    }
    var activity = _WheelActivity.of(position);
    if (activity == null) {
      activity = _WheelActivity(position);
      position.beginActivity(activity);
    }
    activity.add(delta * _gain(activity.since(at)) / _decay, at);
  }

  // Carries a trackpad's lift on at `velocity`, in place of Flutter's fling.
  static void fling(ScrollPositionWithSingleContext position, double velocity) {
    if (_reduced) return;
    position.beginActivity(_WheelActivity(position)..run(velocity));
  }

  // 1 for a notch long after the last, rising with the square of the turning rate.
  static double _gain(Duration? since) {
    if (since == null || since <= Duration.zero) return 1;
    final rate = Duration.microsecondsPerSecond / since.inMicroseconds;
    final over = math.max(0.0, rate - _slowRate) / _slowRate;
    return math.min(1 + over * over, _maxGain);
  }

  // The list a mouse wheel event would scroll, when wheel momentum should take it.
  static ScrollPosition? _claim(PointerSignalEvent event) {
    final position = _WheelPhysics.seen;
    if (event is! PointerScrollEvent || event.kind != PointerDeviceKind.mouse) return null;
    if (position == null || position is! ScrollPositionWithSingleContext) return null;
    // Shift turns the wheel sideways, which Flutter's list works out itself.
    final keys = HardwareKeyboard.instance.logicalKeysPressed;
    if (keys.any(const MaterialScrollBehavior().pointerAxisModifiers.contains)) return null;
    final delta = _deltaOf(position, event);
    final target = (position.pixels + delta).clamp(
      position.minScrollExtent,
      position.maxScrollExtent,
    );
    // The same test the list makes before it takes the turn.
    return delta == 0 || target == position.pixels ? null : position;
  }

  // A wheel event's pixels along the list's axis, in its scroll direction.
  static double _deltaOf(ScrollPosition position, PointerScrollEvent event) {
    final delta = switch (axisDirectionToAxis(position.axisDirection)) {
      Axis.horizontal => event.scrollDelta.dx,
      Axis.vertical => event.scrollDelta.dy,
    };
    return axisDirectionIsReversed(position.axisDirection) ? -delta : delta;
  }
}

// Notes the list whose wheel test runs last; the binding resolves a turn right after the
// list that takes it runs that test.
class _WheelPhysics extends ScrollPhysics {
  const _WheelPhysics({super.parent});

  static ScrollPosition? seen;
  // While a trackpad lifts, the list it dragged and the speed it left with.
  static var lifting = false;
  static ({ScrollPositionWithSingleContext position, double velocity})? flung;

  @override
  _WheelPhysics applyTo(ScrollPhysics? ancestor) => _WheelPhysics(parent: buildParent(ancestor));

  // Flutter's fling starts, and the binding swaps it for the wheel's run. A list already past
  // its end (a bouncing platform's) keeps Flutter's way back.
  @override
  Simulation? createBallisticSimulation(ScrollMetrics position, double velocity) {
    if (lifting &&
        flung == null &&
        velocity != 0 &&
        position is ScrollPositionWithSingleContext &&
        !position.outOfRange) {
      flung = (position: position, velocity: velocity);
    }
    return super.createBallisticSimulation(position, velocity);
  }

  @override
  bool shouldAcceptUserOffset(ScrollMetrics position) {
    final accepts = super.shouldAcceptUserOffset(position);
    if (accepts && position is ScrollPosition) seen = position;
    return accepts;
  }

  // A list stretching past its end may go there.
  @override
  double applyBoundaryConditions(ScrollMetrics position, double value) {
    if (position is ScrollPosition && (_WheelActivity.of(position)?.stretching ?? false)) {
      return 0;
    }
    return super.applyBoundaryConditions(position, value);
  }
}

class _WheelResolver extends PointerSignalResolver {
  var _taken = false;

  @override
  void register(PointerSignalEvent event, PointerSignalResolvedCallback callback) {
    if (_taken) return;
    _taken = true;
    final position = WheelMomentum._claim(event);
    if (position == null) return super.register(event, callback);
    super.register(event, (event) {
      final turned = event as PointerScrollEvent;
      WheelMomentum.turn(position, WheelMomentum._deltaOf(position, turned), turned.timeStamp);
      turned.respond(allowPlatformDefault: false);
    });
  }

  @override
  void resolve(PointerSignalEvent event) {
    super.resolve(event);
    _taken = false;
  }
}

class _WheelActivity extends ScrollActivity {
  _WheelActivity(this._position) : super(_position) {
    _running[_position] = this;
    _ticker = _position.context.vsync.createTicker(_tick)..start();
  }

  // The wheel run each list has going, until another activity takes over.
  static final _running = Expando<_WheelActivity>();

  static _WheelActivity? of(ScrollPosition position) => _running[position];

  // The fastest a list runs into its end, which caps how far it stretches.
  static const _maxStretchSpeed = 2500.0;
  // Below this speed, in pixels a second, what is left to travel is under a pixel, and
  // goes in one step.
  static const _rest = 5.0;

  final ScrollPositionWithSingleContext _position;
  late final Ticker _ticker;
  var _speed = 0.0;
  Duration? _lastTurn;
  Duration? _lastTick;
  SpringSimulation? _stretch;
  var _stretchedAt = Duration.zero;
  var _edge = 0.0;

  bool get stretching => _stretch != null;

  Duration? since(Duration at) => _lastTurn == null ? null : at - _lastTurn!;

  // Starts the run at `speed`, as a trackpad's fingers left it.
  void run(double speed) => _speed = speed;

  void add(double speed, Duration at) {
    _lastTurn = at;
    if (stretching) {
      // A turn back from the end lets the stretch go; one further in does nothing.
      final away = (_position.pixels > _edge) == (speed < 0);
      if (!away) return;
      _stretch = null;
      _speed = speed;
      return;
    }
    // Turning back stops the run first.
    if (_speed != 0 && _speed.sign != speed.sign) _speed = 0;
    _speed += speed;
  }

  void _tick(Duration elapsed) {
    // The first tick comes a frame after the turn.
    final seconds = _lastTick == null
        ? 1 / 60
        : (elapsed - _lastTick!).inMicroseconds / Duration.microsecondsPerSecond;
    _lastTick = elapsed;
    final stretch = _stretch;
    if (stretch != null) {
      final t = (elapsed - _stretchedAt).inMicroseconds / Duration.microsecondsPerSecond;
      delegate.setPixels(stretch.x(t));
      if (stretch.isDone(t)) delegate.goBallistic(0);
      return;
    }
    final keep = math.exp(-seconds / WheelMomentum._decay);
    final step = _speed * WheelMomentum._decay * (1 - keep);
    _speed *= keep;
    final over = delegate.setPixels(_position.pixels + step);
    if (over != 0) {
      _edge = over > 0 ? _position.maxScrollExtent : _position.minScrollExtent;
      final speed = _speed.clamp(-_maxStretchSpeed, _maxStretchSpeed);
      _stretch = SpringSimulation(Motion.spring, _edge, _edge, speed, snapToEnd: true);
      _stretchedAt = elapsed;
      return;
    }
    if (_speed.abs() < _rest) {
      // What is left of the run, so the notches add up to their distance exactly.
      delegate.setPixels(_position.pixels + _speed * WheelMomentum._decay);
      delegate.goBallistic(0);
    }
  }

  @override
  bool get shouldIgnorePointer => false;

  @override
  bool get isScrolling => true;

  @override
  double get velocity => _speed;

  @override
  void dispose() {
    if (_running[_position] == this) _running[_position] = null;
    _ticker.dispose();
    super.dispose();
  }
}
