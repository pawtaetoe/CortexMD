// The app's one scroll setup (docs/03 §4), set app-wide so every list scrolls as the page does:
// - the mouse wheel and a trackpad's lift run on `WheelMomentum` and spring past the ends;
// - touch keeps Flutter's own fling;
// - a computer shows the page's scrollbar, which a sideways list asks for with `AppScrollbar`.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'wheel_scroll.dart';

class AppScrollBehavior extends MaterialScrollBehavior {
  const AppScrollBehavior();

  @override
  ScrollPhysics getScrollPhysics(BuildContext context) =>
      WheelMomentum.physics(super.getScrollPhysics(context));

  @override
  Widget buildScrollbar(BuildContext context, Widget child, ScrollableDetails details) =>
      switch (axisDirectionToAxis(details.direction)) {
        Axis.vertical => AppScrollbar(controller: details.controller!, child: child),
        // Most sideways lists (tabs, code lines) would only be covered by one.
        Axis.horizontal => child,
      };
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
