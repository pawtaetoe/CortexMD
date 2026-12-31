import 'package:flutter/material.dart';

import 'tokens.dart';

// A shortcut drawn as a key cap, as the platform writes it ("Ctrl+K", "⌘K"). It is for the
// eye only: the entry it sits in says what it does.
class KeyCap extends StatelessWidget {
  const KeyCap(this.label, {super.key});

  final String label;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ExcludeSemantics(
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(Space.radiusMark),
          border: Border.all(color: palette.quoteRail),
        ),
        child: Text(
          label,
          maxLines: 1,
          style: TextStyle(fontSize: Font.small, color: palette.muted),
        ),
      ),
    );
  }
}
