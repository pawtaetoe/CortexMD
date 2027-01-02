// Settings → People: the people the user shares with, then, for a server's admin, everyone with
// an account on it.
import 'package:flutter/material.dart';

import '../../state/workspace.dart';
import 'account_sections.dart';
import 'peers_settings.dart';
import 'signed_in.dart';

class PeopleSettings extends StatelessWidget {
  const PeopleSettings({super.key, required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      PeersSection(workspace: workspace),
      WhenSignedIn(
        workspace: workspace,
        builder: (_, _) => PeopleSection(workspace: workspace),
      ),
    ],
  );
}
