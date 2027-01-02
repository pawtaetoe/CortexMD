// One pressable sidebar row of an icon and a label, marked as current while its view shows
// (React's `aria-current="page"`): the sidebar's views and the GitHub group's rows.
import 'package:flutter/material.dart';

import '../kit/pressable.dart';
import '../kit/tokens.dart';

class FootRow extends StatelessWidget {
  const FootRow({
    super.key,
    required this.icon,
    required this.label,
    required this.open,
    required this.onPressed,
  });

  final IconData icon;
  final String label;
  // Whether the active tab shows this row's view.
  final bool open;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    // Pressable reads it out as selected, the current place.
    return Pressable(
      onPressed: onPressed,
      selected: open,
      lifted: true,
      child: Row(
        children: [
          Icon(icon, size: 18, color: open ? palette.text : palette.muted),
          const SizedBox(width: Space.sm),
          Flexible(
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: Font.ui,
                color: open ? palette.text : palette.muted,
                fontWeight: open ? FontWeight.w600 : FontWeight.w400,
              ),
            ),
          ),
        ],
      ),
    );
  }
}
