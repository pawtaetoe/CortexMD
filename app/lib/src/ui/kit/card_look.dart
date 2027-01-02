import 'package:flutter/widgets.dart';

import 'tokens.dart';

// A card: paper lifted by a soft shadow, with no outline. `held` is one being dragged.
BoxDecoration cardLook(
  Palette palette, {
  Color? fill,
  double radius = Space.radiusCard,
  bool held = false,
}) => BoxDecoration(
  color: fill ?? palette.raised,
  borderRadius: BorderRadius.circular(radius),
  boxShadow: held ? Elevation.raised(palette) : Elevation.lift(palette),
);
