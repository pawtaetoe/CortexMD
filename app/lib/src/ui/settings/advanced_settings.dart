// Settings → Advanced: what developers use, folded away so the rest of Settings reads plainly.
// Opening it shows the GitHub tokens and the repositories linked in sidebar sections, agent
// access on this computer, and, while signed in to a server, the agent tokens (or, when that
// can't be checked, why, with Try again).
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/settings.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'agent_access_settings.dart';
import 'github_settings.dart';
import 'server_settings.dart';
import 'settings_parts.dart';

class AdvancedSettings extends StatefulWidget {
  const AdvancedSettings({super.key, required this.workspace, this.serverSeen});

  final Workspace workspace;
  // Fires when the sign-in to a server may have changed elsewhere in Settings.
  final Listenable? serverSeen;

  @override
  State<AdvancedSettings> createState() => _AdvancedSettingsState();
}

class _AdvancedSettingsState extends State<AdvancedSettings> {
  var _open = false;
  // Whether this device is signed in to a server, read on opening, for the agent sections;
  // null until known.
  bool? _paired;
  // Connecting Claude Code makes a token, so the tokens are listed afresh.
  var _connected = 0;
  // Why that read failed; the agent tokens section then says so, with Try again.
  String? _failure;

  @override
  void initState() {
    super.initState();
    widget.serverSeen?.addListener(_serverSeen);
  }

  @override
  void dispose() {
    widget.serverSeen?.removeListener(_serverSeen);
    super.dispose();
  }

  void _serverSeen() {
    if (_open) _readServer();
  }

  Future<void> _toggle() async {
    setState(() => _open = !_open);
    if (_open) await _readServer();
  }

  Future<void> _readServer() async {
    setState(() => _failure = null);
    try {
      final ServerState state = await widget.workspace.backend.serverState();
      if (mounted) setState(() => _paired = state.enabled && state.signedIn);
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _paired = null;
          _failure = failureWords(error);
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final workspace = widget.workspace;
    // A heading screen readers can jump to, that says whether it is open.
    final heading = Semantics(
      header: true,
      expanded: _open,
      label: 'Advanced',
      child: Pressable(
        onPressed: _toggle,
        padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.sm),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  const ExcludeSemantics(child: SettingsHeading('Advanced')),
                  const SizedBox(height: Space.xs),
                  Text(
                    'For developers: GitHub issues and repositories, and tokens for agents.',
                    style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
                  ),
                ],
              ),
            ),
            AnimatedRotation(
              turns: _open ? 0.5 : 0,
              duration: Motion.reduced(context) ? Duration.zero : Motion.switchFor(context),
              curve: Motion.curve,
              child: Icon(AppIcons.expanded, color: palette.muted),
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
          GitHubSettingsSection(workspace: workspace),
          // A phone runs no endpoint for agents.
          if (onComputer(context))
            AgentAccessSection(
              workspace: workspace,
              signedIn: _paired,
              onConnected: () => setState(() => _connected++),
            ),
          if (_failure case final failure?)
            SettingsSection(
              title: 'Agent tokens',
              children: [
                FailureRetry(
                  'Couldn’t check whether this device is signed in to a server. $failure',
                  onRetry: _readServer,
                ),
              ],
            )
          else if (_paired ?? false)
            AgentTokensSection(key: ValueKey(_connected), workspace: workspace),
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
          Reveal(open: _open, child: body),
        ],
      ),
    );
  }
}
