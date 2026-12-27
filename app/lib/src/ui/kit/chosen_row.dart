// The row the arrow keys are on in a list whose focus stays in a field or on the menu itself, as
// the palette's: a bar at its start, as its fill alone is too faint to see, and its name read
// out as the keys move.
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'tokens.dart';

class ChosenBar extends StatelessWidget {
  const ChosenBar({super.key, required this.chosen, required this.child});

  final bool chosen;
  // The row with its fill, the bar at its start edge.
  final Widget child;

  static const _width = 2.0;

  @override
  Widget build(BuildContext context) => Stack(
    fit: StackFit.passthrough,
    children: [
      child,
      if (chosen)
        PositionedDirectional(
          start: 0,
          top: Space.tight,
          bottom: Space.tight,
          width: _width,
          child: IgnorePointer(
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: Palette.of(context).accent,
                borderRadius: BorderRadius.circular(_width / 2),
              ),
            ),
          ),
        ),
    ],
  );
}

// Says the row the keys moved to: "Meetings, 3 of 12", for index 2 of 12.
void sayChosen(BuildContext context, String name, int index, int count) =>
    SemanticsService.sendAnnouncement(
      View.of(context),
      '$name, ${index + 1} of $count',
      Directionality.of(context),
    );
