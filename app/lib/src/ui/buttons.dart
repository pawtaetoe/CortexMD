// Labelled buttons over Pressable: a primary one in the accent, a destructive one in red, and
// a quiet one with a hairline border. While `busy`, a button is off and says so. LabelButton's
// text centres vertically in its minimum height.
import 'package:flutter/widgets.dart';

import 'layout.dart';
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
  });

  final String label;
  final VoidCallback? onPressed;
  final ButtonTone tone;
  final bool busy;
  final FocusNode? focusNode;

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
    return Opacity(
      opacity: enabled ? 1 : 0.55,
      child: Pressable(
        onPressed: enabled ? onPressed : null,
        focusNode: focusNode,
        fill: fill,
        hoverFill: hover,
        padding: EdgeInsets.zero,
        child: Container(
          // A finger's height on a phone.
          constraints: BoxConstraints(minHeight: isPhone(context) ? touchTarget : 32),
          padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: 6),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(Space.radiusSm),
            border: Border.all(color: edge),
          ),
          child: Center(
            widthFactor: 1,
            heightFactor: 1,
            child: Text(
              label,
              textAlign: TextAlign.center,
              style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w500, color: text),
            ),
          ),
        ),
      ),
    );
  }
}
