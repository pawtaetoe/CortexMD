// A button that is only an icon, named for screen readers and, on hover or long press, in a
// tooltip. It is a Pressable, so it has the soft fill, the focus ring, Enter and Space, and a
// finger's hit area on a phone.
import 'package:flutter/material.dart';

import 'pressable.dart';
import 'tokens.dart';

class AppIconButton extends StatelessWidget {
  const AppIconButton({
    super.key,
    required this.icon,
    required this.label,
    required this.onPressed,
    this.size = 22,
    this.color,
    this.focusNode,
  });

  final IconData icon;
  // The tooltip and what screen readers say.
  final String label;
  final VoidCallback? onPressed;
  final double size;
  // The icon's colour; Muted by default.
  final Color? color;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Tooltip(
      message: label,
      excludeFromSemantics: true,
      child: Pressable(
        onPressed: onPressed,
        label: label,
        focusNode: focusNode,
        padding: const EdgeInsets.all(Space.sm),
        child: Icon(
          icon,
          size: size,
          color: onPressed == null ? palette.faint : color ?? palette.muted,
        ),
      ),
    );
  }
}
