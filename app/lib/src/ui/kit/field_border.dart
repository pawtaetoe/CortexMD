// A field's edge: Outline, or 2 px Danger with an error; focused, it takes the app's 2 px ink
// ring with a 2 px gap round that edge, drawn inside the field so no scroll view cuts it.
import 'dart:ui' show ClipOp;

import 'package:flutter/material.dart';

import 'tokens.dart';

InputBorder fieldBorder(Palette palette, {bool focused = false, bool error = false}) => FieldBorder(
  borderRadius: BorderRadius.circular(Space.radius),
  borderSide: BorderSide(color: error ? palette.error : palette.outline, width: error ? 2 : 1),
  ring: focused ? palette.focus : null,
);

// A field with no edge of its own, which still takes the ring.
InputBorder quietBorder(Palette palette) => WidgetStateInputBorder.resolveWith(
  (states) => FieldBorder(
    borderSide: BorderSide.none,
    borderRadius: BorderRadius.circular(Space.radius),
    ring: states.contains(WidgetState.focused) ? palette.focus : null,
  ),
);

class FieldBorder extends OutlineInputBorder {
  const FieldBorder({super.borderSide, super.borderRadius, super.gapPadding, this.ring});

  // The focus ring's colour; null while unfocused.
  final Color? ring;

  static const ringWidth = 2.0;
  static const ringGap = 2.0;

  @override
  FieldBorder copyWith({BorderSide? borderSide, BorderRadius? borderRadius, double? gapPadding}) =>
      FieldBorder(
        borderSide: borderSide ?? this.borderSide,
        borderRadius: borderRadius ?? this.borderRadius,
        gapPadding: gapPadding ?? this.gapPadding,
        ring: ring,
      );

  @override
  FieldBorder scale(double t) => FieldBorder(
    borderSide: borderSide.scale(t),
    borderRadius: borderRadius * t,
    gapPadding: gapPadding * t,
    ring: ring,
  );

  // The ring shows at once, so nothing eases between borders.
  @override
  ShapeBorder lerpFrom(ShapeBorder? a, double t) => this;

  @override
  ShapeBorder lerpTo(ShapeBorder? b, double t) => b ?? this;

  @override
  void paint(
    Canvas canvas,
    Rect rect, {
    double? gapStart,
    double gapExtent = 0.0,
    double gapPercentage = 0.0,
    TextDirection? textDirection,
  }) {
    final ring = this.ring;
    if (ring == null) {
      super.paint(
        canvas,
        rect,
        gapStart: gapStart,
        gapExtent: gapExtent,
        gapPercentage: gapPercentage,
        textDirection: textDirection,
      );
      return;
    }
    canvas.save();
    // A floating label sits on the top edge, so neither line crosses it.
    if (gapStart != null && gapExtent > 0 && gapPercentage > 0) {
      final width = (gapExtent + gapPadding * 2) * gapPercentage;
      final start = textDirection == TextDirection.rtl
          ? gapStart + gapPadding - width
          : gapStart - gapPadding;
      canvas.clipRect(
        Rect.fromLTWH(rect.left + start, rect.top - 1, width, ringWidth + ringGap + 4),
        clipOp: ClipOp.difference,
      );
    }
    final outer = borderRadius.toRRect(rect);
    canvas.drawDRRect(outer, outer.deflate(ringWidth), Paint()..color = ring);
    super.paint(canvas, rect.deflate(ringWidth + ringGap), textDirection: textDirection);
    canvas.restore();
  }

  @override
  bool operator ==(Object other) => other is FieldBorder && super == other && other.ring == ring;

  @override
  int get hashCode => Object.hash(super.hashCode, ring);
}
