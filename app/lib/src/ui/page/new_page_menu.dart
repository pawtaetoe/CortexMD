// The ▾ beside New page: it lists the templates, so a page can start from one without
// knowing where they live. It shows only where there is one to pick and pages can be made.
import 'package:flutter/material.dart';

import '../../state/page_paths.dart';
import '../../state/workspace.dart';
import '../keys.dart';
import '../kit/app_icons.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';

// Each template by title, which names a page made from it; its side too where there are several.
List<MenuItem> templateEntries(Workspace workspace) => [
  if (workspace.templates.isNotEmpty) const MenuHeading('From a template'),
  for (final (path, title) in workspace.templates)
    MenuEntry(
      title,
      () => workspace.nameFromTemplate!(path, title),
      icon: AppIcons.template,
      hint: workspace.serverShown
          ? (workspace.sidebar.section(sideOf(path))?.name ?? 'This device')
          : null,
    ),
];

class NewPageMenuButton extends StatelessWidget {
  const NewPageMenuButton({super.key, required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([workspace.sidebar.treesShown, workspace.vaultReadOnly]),
      builder: (context, _) {
        // Nothing is made in a vault opened read-only.
        if (workspace.nameFromTemplate == null ||
            workspace.vaultReadOnly.value ||
            workspace.templates.isEmpty) {
          return const SizedBox.shrink();
        }
        return Builder(
          builder: (button) => Pressable(
            onPressed: () => showMenuFrom(button, _entries()),
            label: 'New page from a template',
            padding: const EdgeInsets.all(Space.tight),
            child: Icon(AppIcons.dropdown, size: 16, color: palette.muted),
          ),
        );
      },
    );
  }

  List<MenuItem> _entries() => [
    MenuEntry('Blank page', () => workspace.newPage(), icon: AppIcons.newPage, keys: keyLabel('N')),
    ...templateEntries(workspace),
  ];
}
