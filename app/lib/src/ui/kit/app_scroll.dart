// The app's one scroll setup (docs/03 §4), set app-wide so every list scrolls as the page does:
// - the mouse wheel and a trackpad's lift run on `WheelMomentum` and spring past the ends;
// - touch keeps Flutter's own fling;
// - a computer shows the page's scrollbar, which a sideways list asks for with `AppScrollbar`.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'tokens.dart';
import 'wheel_scroll.dart';

class AppScrollBehavior extends MaterialScrollBehavior {
  const AppScrollBehavior({this.gutter = 0});

  // Room kept beside an upright list, where its scrollbar lies.
  final double gutter;

  @override
  ScrollPhysics getScrollPhysics(BuildContext context) =>
      WheelMomentum.physics(super.getScrollPhysics(context));

  @override
  Widget buildScrollbar(BuildContext context, Widget child, ScrollableDetails details) =>
      switch (axisDirectionToAxis(details.direction)) {
        Axis.vertical => AppScrollbar(
          controller: details.controller!,
          child: gutter == 0
              ? child
              : Padding(
                  padding: EdgeInsets.only(right: gutter),
                  child: child,
                ),
        ),
        // Most sideways lists (tabs, code lines) would only be covered by one.
        Axis.horizontal => child,
      };

  @override
  bool shouldNotify(AppScrollBehavior oldDelegate) => gutter != oldDelegate.gutter;
}

// Keeps the upright list inside clear of its own scrollbar, in place of padding at its right.
// Never nest one list in another here: each would keep the room.
class ScrollGutter extends StatelessWidget {
  const ScrollGutter({super.key, required this.child});

  final Widget child;

  // A scrollbar and its margin.
  static const width = Space.snug;

  @override
  Widget build(BuildContext context) => ScrollConfiguration(
    behavior: const AppScrollBehavior(gutter: width),
    child: child,
  );
}

// The page's scrollbar for the list `controller` drives: on a computer only, as phones show
// none.
class AppScrollbar extends StatelessWidget {
  const AppScrollbar({super.key, required this.controller, required this.child});

  final ScrollController controller;
  final Widget child;

  @override
  Widget build(BuildContext context) => switch (defaultTargetPlatform) {
    TargetPlatform.linux ||
    TargetPlatform.macOS ||
    TargetPlatform.windows => Scrollbar(controller: controller, child: child),
    TargetPlatform.android || TargetPlatform.fuchsia || TargetPlatform.iOS => child,
  };
}
