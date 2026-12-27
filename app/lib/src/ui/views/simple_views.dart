// The column the views besides a page share (New tab, Settings, the Bin).
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show ScrollCacheExtent;

import '../layout.dart';
import '../kit/tokens.dart';

class ViewColumn extends StatelessWidget {
  const ViewColumn({
    super.key,
    this.title,
    required this.children,
    this.trailing,
    this.cacheExtent,
  });

  // None for New tab, so it doesn't read as a page.
  final String? title;
  final List<Widget> children;
  // Beside the title, such as the Bin's side switch.
  final Widget? trailing;
  // How far past the screen rows are built; all of them when a view scrolls to one of its parts.
  final ScrollCacheExtent? cacheExtent;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return LayoutBuilder(
      builder: (context, constraints) {
        final side = ((constraints.maxWidth - Space.noteWidth) / 2).clamp(
          viewSide(context),
          double.infinity,
        );
        return ListView(
          scrollCacheExtent: cacheExtent,
          padding: EdgeInsets.fromLTRB(
            side,
            isPhone(context) ? Space.xl : Space.xxl,
            side,
            viewBottomRoom,
          ),
          children: [
            if (title case final title?) ...[
              // What is beside the title goes under it where the two don't fit.
              Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.end,
                spacing: Space.md,
                runSpacing: Space.sm,
                children: [
                  Semantics(header: true, child: Text(title, style: Font.titleStyle(palette.text))),
                  ?trailing,
                ],
              ),
              const SizedBox(height: Space.lg),
            ],
            ...children,
          ],
        );
      },
    );
  }
}

TextStyle viewWords(Palette palette) =>
    TextStyle(fontSize: Font.body, height: Font.bodyHeight, color: palette.muted);
