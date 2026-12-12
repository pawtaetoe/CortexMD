// A row of choices, one chosen (Appearance's theme and font, the Bin's side, the page menu's
// width and text size): the chosen one raised on a sunken strip.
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
    this.spokenOf,
    this.compact = false,
  });

  // What the choice is, for screen readers.
  final String label;
  final List<T> values;
  final String Function(T value) nameOf;
  final T chosen;
  final ValueChanged<T> onChosen;
  // What screen readers say for a choice whose name is short ("S"); its name otherwise.
  final String Function(T value)? spokenOf;
  // Tighter, for a strip inside a menu.
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: label,
      container: true,
      explicitChildNodes: true,
      child: Container(
        padding: const EdgeInsets.all(Space.xxs),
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
                  label: spokenOf?.call(value),
                  fill: value == chosen ? palette.raised : null,
                  hoverFill: value == chosen ? palette.raised : null,
                  padding: EdgeInsets.symmetric(
                    horizontal: compact ? Space.sm : Space.md,
                    vertical: compact ? 3 : 5,
                  ),
                  child: ExcludeSemantics(
                    excluding: spokenOf != null,
                    child: Text(
                      nameOf(value),
                      style: TextStyle(
                        fontSize: Font.uiFor(context),
                        fontWeight: value == chosen ? FontWeight.w600 : FontWeight.w400,
                        color: value == chosen ? palette.text : palette.muted,
                      ),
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
