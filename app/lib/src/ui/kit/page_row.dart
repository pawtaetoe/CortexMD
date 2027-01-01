// A sub-page as a row of its parent's text: its icon and title, which open it. It looks the
// same standing in a line of the editor and after the text.
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../layout.dart';
import 'app_icons.dart';
import 'pressable.dart';
import 'tokens.dart';

class PageRow extends StatelessWidget {
  const PageRow({
    super.key,
    required this.title,
    required this.onPressed,
    this.icon,
    this.onMiddleClick,
    this.style = const TextStyle(fontSize: Font.body, height: Font.bodyHeight),
    this.inLine = false,
  });

  final String title;
  // The page's own icon; the plain page icon without one.
  final String? icon;
  final VoidCallback? onPressed;
  final VoidCallback? onMiddleClick;
  final TextStyle style;
  // Whether it stands in an editor line, which scales what it holds by the text size itself.
  final bool inLine;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = title.isEmpty ? 'Untitled' : title;
    final size = style.fontSize ?? Font.body;
    final scale = MediaQuery.textScalerOf(context).scale(size) / size;
    final own = inLine ? 1.0 : scale;
    final unit = inLine ? 1 / scale : 1.0;
    final lineHeight = size * (style.height ?? 1) * own;
    // A finger's height together with the gap above, so a block's handle stays beside it.
    final spare = ((minHit(context) - Space.md) * unit - lineHeight) / 2;
    final words = style.copyWith(color: palette.text, fontWeight: FontWeight.w500);
    final row = Row(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        // Beside the title's first line, however many it takes.
        SizedBox(
          height: lineHeight,
          child: Center(
            widthFactor: 1,
            child: ExcludeSemantics(
              child: icon == null
                  ? Icon(AppIcons.page, size: size * own * 1.1, color: palette.muted)
                  : Text(icon!, style: TextStyle(fontSize: size)),
            ),
          ),
        ),
        SizedBox(width: Space.tight * unit),
        Flexible(
          child: ExcludeSemantics(child: Text(shown, style: words)),
        ),
      ],
    );
    return Semantics(
      link: true,
      child: Pressable(
        label: 'Page $shown',
        onPressed: onPressed,
        onMiddleClick: onMiddleClick,
        growHit: false,
        padding: EdgeInsets.symmetric(horizontal: Space.xs * unit, vertical: math.max(0, spare)),
        child: inLine ? MediaQuery.withNoTextScaling(child: row) : row,
      ),
    );
  }
}
