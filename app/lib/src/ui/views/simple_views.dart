// The column the views besides a page share (New tab, Settings, the Bin).
import 'package:flutter/material.dart';

import '../layout.dart';
import '../tokens.dart';

// Room kept under the last block, so it scrolls clear of the window's foot.
const _bottomRoom = 120.0;

class ViewColumn extends StatelessWidget {
  const ViewColumn({super.key, this.title, required this.children, this.trailing});

  // None for New tab, so it doesn't read as a page.
  final String? title;
  final List<Widget> children;
  // Beside the title, such as the Bin's side switch.
  final Widget? trailing;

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
          padding: EdgeInsets.fromLTRB(
            side,
            isPhone(context) ? Space.xl : Space.xxl,
            side,
            _bottomRoom,
          ),
          children: [
            if (title case final title?) ...[
              Row(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  Expanded(
                    child: Semantics(
                      header: true,
                      child: Text(
                        title,
                        style: TextStyle(
                          fontSize: Font.title,
                          fontWeight: FontWeight.w600,
                          height: 1.2,
                          letterSpacing: -0.6,
                          color: palette.text,
                        ),
                      ),
                    ),
                  ),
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
