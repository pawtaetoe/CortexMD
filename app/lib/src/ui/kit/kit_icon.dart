// An icon from the map. The outline set has no filled dot, so `colourDot` is drawn.
import 'package:flutter/widgets.dart';

import 'app_icons.dart';

class KitIcon extends StatelessWidget {
  const KitIcon(this.icon, {super.key, required this.size, required this.color});

  final IconData icon;
  final double size;
  final Color color;

  @override
  Widget build(BuildContext context) => icon == AppIcons.colourDot
      ? SizedBox.square(
          dimension: size,
          child: Center(
            child: Container(
              width: size * 5 / 6,
              height: size * 5 / 6,
              decoration: BoxDecoration(color: color, shape: BoxShape.circle),
            ),
          ),
        )
      : Icon(icon, size: size, color: color);
}
