// "+ New" under a folder view, or at the foot of a board's column: adds a sub-page that starts
// with `properties` (a column's status), opened to be named. Absent where the pages are read-only.
import 'package:flutter/material.dart';

import '../kit/app_icons.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'relation_picker.dart';

class NewPageButton extends StatelessWidget {
  const NewPageButton({super.key, required this.links, this.properties = const {}, this.into});

  final FolderLinks links;
  final Map<String, Object?> properties;
  // What screen readers hear it adds to, such as a column's name.
  final String? into;

  @override
  Widget build(BuildContext context) {
    final add = links.addPage;
    if (add == null) return const SizedBox.shrink();
    final palette = Palette.of(context);
    return Align(
      alignment: Alignment.centerLeft,
      child: Pressable(
        onPressed: () => add(properties),
        label: into == null ? 'Add a page' : 'Add a page to $into',
        padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.sm),
        child: ExcludeSemantics(
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(AppIcons.newPage, size: 16, color: palette.muted),
              const SizedBox(width: Space.xs),
              Text(
                'New',
                style: TextStyle(fontSize: Font.ui, color: palette.muted),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
