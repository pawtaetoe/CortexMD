// Look & Motion's timings (docs/03 §4): views crossfade, menus scale in a little, colours
// ease; nothing moves under reduced motion but short fades.
import 'package:flutter/widgets.dart';

abstract final class Motion {
  // A view change: opacity only, ease-out.
  static const view = Duration(milliseconds: 150);
  // Menus and popups opening, and their backdrops.
  static const overlay = Duration(milliseconds: 120);
  // Hover and press colour changes.
  static const colour = Duration(milliseconds: 120);
  static const curve = Curves.easeOut;
  // Menus grow from this scale.
  static const menuScale = 0.98;

  // Whether the platform asks for less motion.
  static bool reduced(BuildContext context) => MediaQuery.disableAnimationsOf(context);

  // A tab or page switch: instant under reduced motion (docs/03 §4 item 10).
  static Duration switchFor(BuildContext context) => reduced(context) ? Duration.zero : view;
}
