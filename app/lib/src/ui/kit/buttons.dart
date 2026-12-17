// Labelled buttons over Pressable: a primary one in the accent, a destructive one in red, and
// a quiet one with a hairline border. While `busy`, a button is off, spins in place of its
// words and says it is working. LabelButton's text centres vertically in its minimum height.
import 'package:flutter/material.dart';

import '../layout.dart';
import 'motion.dart';
import 'pressable.dart';
import 'tokens.dart';

enum ButtonTone { primary, destructive, quiet }

class LabelButton extends StatelessWidget {
  const LabelButton(
    this.label, {
    super.key,
    required this.onPressed,
    this.tone = ButtonTone.quiet,
    this.busy = false,
    this.focusNode,
    this.expanded,
    this.spoken,
  });

  final String label;
  // What screen readers say in place of the label, such as "Role: Write".
  final String? spoken;
  final VoidCallback? onPressed;
  final ButtonTone tone;
  final bool busy;
  final FocusNode? focusNode;
  // Set on a button that opens a menu: it ends in a chevron and says whether the menu is open.
  final bool? expanded;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final enabled = onPressed != null && !busy;
    final (Color fill, Color hover, Color text, Color edge) = switch (tone) {
      ButtonTone.primary => (
        palette.accentFill,
        palette.accentHover,
        palette.onAccent,
        palette.accentFill,
      ),
      ButtonTone.destructive => (
        palette.errorFill,
        palette.errorHover,
        palette.onAccent,
        palette.errorFill,
      ),
      ButtonTone.quiet => (palette.raised, palette.hover, palette.text, palette.border),
    };
    final name = Text(
      label,
      textAlign: TextAlign.center,
      style: TextStyle(fontSize: Font.uiFor(context), fontWeight: FontWeight.w500, color: text),
    );
    final words = expanded == null
        ? name
        : Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(child: name),
              const SizedBox(width: Space.xs),
              Icon(Icons.expand_more, size: 16, color: text),
            ],
          );
    final button = Opacity(
      opacity: enabled ? 1 : Palette.disabledOpacity,
      child: Pressable(
        onPressed: enabled ? onPressed : null,
        focusNode: focusNode,
        label: busy ? '${spoken ?? label}, working' : spoken,
        fill: fill,
        hoverFill: hover,
        padding: EdgeInsets.zero,
        child: Container(
          // A finger's height on a phone.
          constraints: BoxConstraints(minHeight: isPhone(context) ? touchTarget : 32),
          padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.tight),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(Space.radiusSm),
            border: Border.all(color: edge),
          ),
          child: Center(
            widthFactor: 1,
            heightFactor: 1,
            // Busy, a spinner takes the words' place at their size, so nothing moves.
            child: busy
                ? ExcludeSemantics(
                    child: Stack(
                      alignment: Alignment.center,
                      children: [
                        Opacity(opacity: 0, child: words),
                        _Working(colour: text),
                      ],
                    ),
                  )
                : spoken == null
                ? words
                : ExcludeSemantics(child: words),
          ),
        ),
      ),
    );
    return expanded == null ? button : Semantics(expanded: expanded, child: button);
  }
}

// A 14 px spinner; a still arc under reduced motion.
class _Working extends StatelessWidget {
  const _Working({required this.colour});

  final Color colour;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: 14,
    child: CircularProgressIndicator(
      value: Motion.reduced(context) ? 0.75 : null,
      strokeWidth: 2,
      color: colour,
    ),
  );
}
