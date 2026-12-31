// One row of a multi-select list: a tick box, then what it picks. Link repositories and the
// issue's label and assignee pickers share it.
import 'package:flutter/material.dart';

import '../kit/app_icons.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';

class PickRow extends StatelessWidget {
  const PickRow({
    super.key,
    required this.label,
    required this.picked,
    required this.onToggle,
    required this.child,
  });

  // What screen readers say, as the row's content is left out of the tree.
  final String label;
  final bool picked;
  final VoidCallback onToggle;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: onToggle,
      selected: picked,
      label: label,
      padding: const EdgeInsets.all(Space.sm),
      child: ExcludeSemantics(
        child: Row(
          children: [
            Icon(
              picked ? AppIcons.picked : AppIcons.checkboxOff,
              size: 18,
              color: picked ? palette.accent : palette.muted,
            ),
            const SizedBox(width: Space.sm),
            Expanded(child: child),
          ],
        ),
      ),
    );
  }
}
