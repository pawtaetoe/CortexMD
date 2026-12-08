// A row of choices, one chosen (Appearance's theme and font, the Bin's side): the chosen one
// raised on a sunken strip.
import 'package:flutter/widgets.dart';

import 'pressable.dart';
import 'tokens.dart';

class ChoiceStrip<T> extends StatelessWidget {
  const ChoiceStrip({
    super.key,
    required this.label,
    required this.values,
    required this.nameOf,
    required this.chosen,
    required this.onChosen,
  });

  // What the choice is, for screen readers.
  final String label;
  final List<T> values;
  final String Function(T value) nameOf;
  final T chosen;
  final ValueChanged<T> onChosen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: label,
      container: true,
      explicitChildNodes: true,
      child: Container(
        padding: const EdgeInsets.all(2),
        decoration: BoxDecoration(
          color: palette.codeFill,
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: palette.border),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            for (final value in values)
              Semantics(
                inMutuallyExclusiveGroup: true,
                checked: value == chosen,
                child: Pressable(
                  onPressed: () => onChosen(value),
                  fill: value == chosen ? palette.raised : null,
                  hoverFill: value == chosen ? palette.raised : null,
                  padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: 5),
                  child: Text(
                    nameOf(value),
                    style: TextStyle(
                      fontSize: Font.ui - 1,
                      fontWeight: value == chosen ? FontWeight.w600 : FontWeight.w400,
                      color: value == chosen ? palette.text : palette.muted,
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
