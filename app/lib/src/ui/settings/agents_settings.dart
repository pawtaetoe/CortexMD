// Settings → Agents: Connect Claude Code, then the two rarer ways in, each on its own page:
// agents on this computer, and tokens for the server while signed in to one.
import 'package:flutter/material.dart';

import '../../rust/api/agents.dart';
import '../../state/settings_part.dart';
import '../../state/workspace.dart';
import '../layout.dart';
import 'agent_access_settings.dart';
import 'settings_parts.dart';
import 'signed_in.dart';

class AgentsSettings extends StatefulWidget {
  const AgentsSettings({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<AgentsSettings> createState() => _AgentsSettingsState();
}

class _AgentsSettingsState extends State<AgentsSettings>
    with Loads<AgentsSettings, bool>, LoadsSignedIn<AgentsSettings> {
  @override
  Workspace get workspace => widget.workspace;

  @override
  Widget build(BuildContext context) {
    final signedIn = loaded;
    return SettingsSection(
      note: 'Lets agents, such as Claude Code, read and edit your notes.',
      children: [
        SettingsRows([
          // A phone runs no agents of its own.
          if (onComputer(context)) ...[
            ClaudeCodeRow(workspace: workspace, signedIn: signedIn),
            _LocalAgentsLink(workspace: workspace),
          ],
          if (signedIn ?? false)
            SettingsLink(
              label: 'Agent tokens',
              detail: 'For agents that reach your Synced pages through the server.',
              onPressed: () => workspace.settingsPage.value = SettingsPage.agentTokens,
            ),
        ]),
        if (failure case final failure?)
          FailureRetry(
            'Couldn’t check whether this device is signed in to a server. $failure',
            onRetry: reload,
          )
        else if (signedIn == false && !onComputer(context))
          SignInFirst(workspace: workspace, toDo: 'make tokens for agents'),
      ],
    );
  }
}

// The way to the local endpoint's page, saying whether it is on once that is read.
class _LocalAgentsLink extends StatefulWidget {
  const _LocalAgentsLink({required this.workspace});

  final Workspace workspace;

  @override
  State<_LocalAgentsLink> createState() => _LocalAgentsLinkState();
}

class _LocalAgentsLinkState extends State<_LocalAgentsLink>
    with Loads<_LocalAgentsLink, AgentAccess> {
  @override
  Future<AgentAccess> load() => widget.workspace.backend.agentAccess();

  @override
  Widget build(BuildContext context) => SettingsLink(
    label: 'Agents on this computer',
    detail: 'For any agent that can use a local address.',
    value: switch (loaded?.enabled) {
      null => null,
      true => 'On',
      false => 'Off',
    },
    onPressed: () => widget.workspace.settingsPage.value = SettingsPage.localAgents,
  );
}
