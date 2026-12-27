// Grey bars where a listing or a pane will be, while it is read. They hold the height the
// real rows will take, so nothing jumps when they arrive.
import 'package:flutter/widgets.dart';

import 'tokens.dart';

// Whether `snapshot` has nothing to show until its read answers, as at first and when one that
// failed is tried again.
bool firstRead(AsyncSnapshot<Object?> snapshot) =>
    !snapshot.hasData && snapshot.connectionState != ConnectionState.done;

class Skeleton extends StatelessWidget {
  const Skeleton({super.key, required this.label, this.rows = 6, this.lineHeight = 18});

  // What screen readers say while it shows, such as "Reading issues".
  final String label;
  final int rows;
  final double lineHeight;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: label,
      // Never scrolls: a pane too short for the bars cuts them off.
      child: SingleChildScrollView(
        primary: false,
        physics: const NeverScrollableScrollPhysics(),
        child: Column(
          children: [
            for (var at = 0; at < rows; at++)
              Container(
                height: lineHeight,
                margin: const EdgeInsets.symmetric(vertical: Space.snug),
                decoration: BoxDecoration(
                  color: palette.codeFill,
                  borderRadius: BorderRadius.circular(Space.radiusSm),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
