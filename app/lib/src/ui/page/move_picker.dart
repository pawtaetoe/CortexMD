// Move to… (docs/03 §4, Moves): the page picker over the pages the page may move inside,
// Top level first; choosing one moves the page there.
import 'package:flutter/widgets.dart';

import '../../state/page_paths.dart';
import '../../state/workspace.dart';
import '../kit/popup.dart';
import 'page_picker.dart';

Future<void> showMovePicker(BuildContext context, Workspace workspace, String path) async {
  final picked = await showPanel<PickedPage>(
    context,
    (context) => MovePicker(workspace: workspace, path: path),
  );
  if (picked != null) await workspace.movePage(path, parent: picked.path);
}

class MovePicker extends StatelessWidget {
  const MovePicker({super.key, required this.workspace, required this.path});

  final Workspace workspace;
  final String path;

  @override
  Widget build(BuildContext context) {
    final title = workspace.sidebar.titleOf(path) ?? 'the page';
    return PagePicker(
      workspace: workspace,
      heading: 'Move “$title” to',
      action: 'Move inside',
      allowed: (target) => workspace.writable(target) && canMoveTo(path, target),
      first: canMoveTo(path, null)
          ? const PickedPage(null, 'Top level', 'Not inside any page')
          : null,
      nothing: 'There’s no other page to move it into.',
    );
  }
}
