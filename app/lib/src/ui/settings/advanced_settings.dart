// Settings → Advanced: what developers use, folded away so the rest of Settings reads plainly.
// Opening it shows Issues and Manage repository once a repository is connected, the GitHub
// tokens and repositories, agent access on this computer, and, while signed in to a server,
// the agent tokens.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/settings.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../layout.dart';
import '../motion.dart';
import '../pressable.dart';
import '../tokens.dart';
import 'agent_access_settings.dart';
import 'github_settings.dart';
import 'server_settings.dart';

class AdvancedSettings extends StatefulWidget {
  const AdvancedSettings({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<AdvancedSettings> createState() => _AdvancedSettingsState();
}

class _AdvancedSettingsState extends State<AdvancedSettings> {
  var _open = false;
  // Whether this device is signed in to a server, read on opening, for the agent tokens.
  var _paired = false;

  Future<void> _toggle() async {
    setState(() => _open = !_open);
    if (!_open) return;
    try {
      final ServerState state = await widget.workspace.backend.serverState();
      if (mounted) setState(() => _paired = state.enabled && state.signedIn);
    } on Object catch (error) {
      debugPrint('Couldn’t read the server settings: ${failureWords(error)}');
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final workspace = widget.workspace;
    final heading = Semantics(
      expanded: _open,
      child: Pressable(
        onPressed: _toggle,
        padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.sm),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    'Advanced',
                    style: TextStyle(
                      fontSize: Font.body + 1,
                      fontWeight: FontWeight.w600,
                      color: palette.text,
                    ),
                  ),
                  const SizedBox(height: Space.xs),
                  Text(
                    'For developers: GitHub issues and repositories, and tokens for AI agents.',
                    style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
                  ),
                ],
              ),
            ),
            AnimatedRotation(
              turns: _open ? 0.5 : 0,
              duration: Motion.reduced(context) ? Duration.zero : Motion.switchFor(context),
              curve: Motion.curve,
              child: Icon(Icons.expand_more, color: palette.muted),
            ),
          ],
        ),
      ),
    );
    final body = Padding(
      padding: const EdgeInsets.only(top: Space.lg),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ValueListenableBuilder<bool>(
            valueListenable: workspace.issues.connected,
            builder: (context, connected, _) => !connected
                ? const SizedBox.shrink()
                : Padding(
                    padding: const EdgeInsets.only(bottom: Space.lg),
                    child: Wrap(
                      spacing: Space.sm,
                      runSpacing: Space.sm,
                      children: [
                        LabelButton('Open issues', onPressed: workspace.openIssues),
                        for (final repo in workspace.issues.repos.value)
                          LabelButton('Manage $repo', onPressed: () => workspace.openAdmin(repo)),
                      ],
                    ),
                  ),
          ),
          GitHubSettingsSection(workspace: workspace),
          // A phone runs no endpoint for agents.
          if (onComputer(context)) AgentAccessSection(workspace: workspace),
          if (_paired) AgentTokensSection(workspace: workspace),
        ],
      ),
    );
    return Container(
      margin: const EdgeInsets.only(bottom: Space.xl),
      padding: const EdgeInsets.only(top: Space.sm),
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: palette.border)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          heading,
          // At full height at once, fading in; nothing animates height.
          if (_open)
            TweenAnimationBuilder<double>(
              tween: Tween(begin: 0, end: 1),
              duration: Motion.overlay,
              curve: Motion.curve,
              builder: (context, opacity, child) => Opacity(opacity: opacity, child: child),
              child: body,
            ),
        ],
      ),
    );
  }
}
