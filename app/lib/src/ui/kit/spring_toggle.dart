// A 0-to-1 progress that springs to 1 when `on` and back to 0 when not. A flip mid-move
// reverses from where it is, with the speed it has. Under reduced motion it jumps.
import 'package:flutter/physics.dart';
import 'package:flutter/widgets.dart';

import 'motion.dart';

class SpringToggle extends StatefulWidget {
  const SpringToggle({super.key, required this.on, required this.builder});

  final bool on;
  final Widget Function(BuildContext context, double t) builder;

  @override
  State<SpringToggle> createState() => _SpringToggleState();
}

class _SpringToggleState extends State<SpringToggle> with SingleTickerProviderStateMixin {
  late final _progress = AnimationController(vsync: this, value: widget.on ? 1 : 0);

  @override
  void didUpdateWidget(SpringToggle old) {
    super.didUpdateWidget(old);
    if (widget.on == old.on) return;
    final to = widget.on ? 1.0 : 0.0;
    if (Motion.reduced(context)) {
      _progress.value = to;
    } else {
      _progress.animateWith(
        SpringSimulation(Motion.spring, _progress.value, to, _progress.velocity, snapToEnd: true),
      );
    }
  }

  @override
  void dispose() {
    _progress.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: _progress,
    builder: (context, _) => widget.builder(context, _progress.value),
  );
}
