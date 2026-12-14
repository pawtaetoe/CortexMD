// The Files changed tab of a pull request. A placeholder until the diff view replaces this file.
import 'package:flutter/material.dart';

import '../../state/workspace.dart';
import '../tokens.dart';

class PullFilesTab extends StatelessWidget {
  const PullFilesTab({
    super.key,
    required this.workspace,
    required this.pull,
    required this.headSha,
  });

  final Workspace workspace;
  final String pull;
  final String headSha;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(Space.lg),
    child: Text(
      'The changed files show here.',
      style: TextStyle(fontSize: Font.ui, color: Palette.of(context).muted),
    ),
  );
}
