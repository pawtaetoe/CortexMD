// Settings → Advanced → Agent access (docs/02 §6; React's AgentAccessSettings). Desktop only:
// - Connect Claude Code, which gives it the signed-in server.
// - Other agents: the local MCP endpoint's switch, port and status, the client config to copy,
//   and replacing its token.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart';
import '../../core/host_name.dart';
import '../../rust/api/agents.dart';
import '../../state/workspace.dart';
import '../confirm.dart';
import '../kit/buttons.dart';
import '../kit/app_switch.dart';
import '../kit/tokens.dart';
import 'settings_parts.dart';

const _minPort = 1024;
const _maxPort = 65535;
const _connectedDone = 'Connected. Start a new Claude Code session to use it.';
const _connectedOldKept =
    'Connected. Start a new Claude Code session to use it. Its earlier token still works: revoke '
    'it under Agent tokens on the server it came from.';

class AgentAccessSection extends StatefulWidget {
  const AgentAccessSection({
    super.key,
    required this.workspace,
    required this.signedIn,
    this.onConnected,
  });

  final Workspace workspace;
  // Whether this device is signed in to a server; null when that isn't known.
  final bool? signedIn;
  final VoidCallback? onConnected;

  @override
  State<AgentAccessSection> createState() => _AgentAccessSectionState();
}

class _AgentAccessSectionState extends State<AgentAccessSection>
    with Loads<AgentAccessSection, AgentAccess> {
  final _port = TextEditingController();
  var _busy = false;
  // What the last action did, or why it failed; the line keeps its room either way.
  String? _note;
  var _noteFailed = false;
  var _connecting = false;
  String? _connectNote;
  String? _connectFailure;

  Backend get _backend => widget.workspace.backend;

  @override
  Future<AgentAccess> load() async {
    final access = await _backend.agentAccess();
    _port.text = '${access.port}';
    return access;
  }

  @override
  void dispose() {
    _port.dispose();
    super.dispose();
  }

  // Runs one change at a time; `done` says what happened.
  Future<void> _run(Future<AgentAccess?> Function() change, [String? done]) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _note = null;
    });
    try {
      final access = await change();
      if (!mounted) return;
      setState(() {
        if (access != null) {
          loaded = access;
          _port.text = '${access.port}';
        }
        _note = done;
        _noteFailed = false;
      });
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _note = failureWords(error);
          _noteFailed = true;
        });
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _connect() async {
    if (_connecting) return;
    setState(() {
      _connecting = true;
      _connectNote = null;
      _connectFailure = null;
    });
    try {
      final connected = await _backend.connectClaudeCode(hostName());
      if (!mounted) return;
      setState(() => _connectNote = connected.oldTokenKept ? _connectedOldKept : _connectedDone);
      widget.onConnected?.call();
    } on Object catch (error) {
      if (mounted) setState(() => _connectFailure = failureWords(error));
    } finally {
      if (mounted) setState(() => _connecting = false);
    }
  }

  int? get _typedPort {
    final port = int.tryParse(_port.text.trim());
    return port != null && port >= _minPort && port <= _maxPort ? port : null;
  }

  Future<void> _applyPort() async {
    final port = _typedPort;
    if (port == null || port == loaded?.port) return;
    await _run(() => _backend.setAgentPort(port));
  }

  Future<AgentAccess?> _copyConfig() async {
    await Clipboard.setData(ClipboardData(text: await _backend.agentMcpConfig()));
    return null;
  }

  // Asks first, as the old token stops working at once.
  Future<void> _replaceToken() async {
    final sure = await confirm(
      context,
      title: 'Replace the token?',
      body: 'Agents set up with the old one stop working until you give them the new setup text.',
      action: 'Replace token',
    );
    if (!sure || !mounted) return;
    await _run(
      _backend.newAgentToken,
      'New token made. Copy the setup text again for your agents.',
    );
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final access = loaded;
    return SettingsSection(
      title: 'Agent access',
      note: 'Lets agents, such as Claude Code, read and edit your notes.',
      children: [
        SettingsRow(
          label: 'Claude Code',
          detail: widget.signedIn == false
              ? 'Sign in to a server in Settings → Server to connect Claude Code.'
              : 'Connects it to your server for all your projects. It reaches your Synced pages, '
                    'even while CortexMD is closed. After a password change, connect it again.',
          child: LabelButton(
            'Connect Claude Code',
            tone: ButtonTone.primary,
            busy: _connecting,
            onPressed: widget.signedIn == false ? null : _connect,
          ),
        ),
        if (_connectFailure case final failure?) FailureLine(failure) else _NoteLine(_connectNote),
        const SizedBox(height: Space.md),
        Semantics(header: true, child: const SettingsHeading('Other agents')),
        const SizedBox(height: Space.xs),
        Text(
          'For agents on this computer, while CortexMD is open.',
          style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
        ),
        const SizedBox(height: Space.sm),
        ...loadState(context),
        if (access != null) ...[
          SettingsRow(
            label: 'Agent access',
            detail: _status(access),
            child: AppSwitch(
              value: access.enabled,
              onChanged: _busy ? null : (on) => _run(() => _backend.setAgentAccess(on)),
            ),
          ),
          const SizedBox(height: Space.sm),
          ListenableBuilder(
            listenable: _port,
            builder: (context, _) {
              final port = _typedPort;
              return Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.end,
                    children: [
                      SizedBox(
                        width: 140,
                        child: SettingsField(
                          controller: _port,
                          label: 'Port',
                          keyboardType: TextInputType.number,
                          onSubmitted: (_) => _applyPort(),
                        ),
                      ),
                      const SizedBox(width: Space.sm),
                      LabelButton(
                        'Apply',
                        onPressed: _busy || port == null || port == access.port ? null : _applyPort,
                      ),
                    ],
                  ),
                  if (port == null) const FailureLine('Choose a port from $_minPort to $_maxPort.'),
                ],
              );
            },
          ),
          const SizedBox(height: Space.md),
          Wrap(
            spacing: Space.sm,
            runSpacing: Space.sm,
            children: [
              LabelButton(
                'Copy the setup text',
                onPressed: _busy ? null : () => _run(_copyConfig, 'Copied the setup text.'),
              ),
              LabelButton('Replace token…', onPressed: _busy ? null : _replaceToken),
            ],
          ),
          if (!access.tokenSaved) ...[
            const SizedBox(height: Space.sm),
            Text(
              'CortexMD can’t use this computer’s password store, so the token changes each '
              'time it starts. Copy the setup text again after a restart.',
              style: TextStyle(fontSize: Font.small, height: 1.5, color: palette.attention),
            ),
          ],
          _NoteLine(_note, failed: _noteFailed),
        ],
      ],
    );
  }
}

// Always there, so a note coming or going never shifts the section.
class _NoteLine extends StatelessWidget {
  const _NoteLine(this.words, {this.failed = false});

  final String? words;
  final bool failed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(top: Space.sm),
      child: Semantics(
        liveRegion: true,
        // Empty, it keeps the height of one line.
        child: Text(
          words ?? '',
          style: TextStyle(fontSize: Font.small, color: failed ? palette.error : palette.muted),
        ),
      ),
    );
  }
}

String _status(AgentAccess access) => switch (access.status) {
  'running' => 'Running on port ${access.port}',
  'portInUse' => 'Port ${access.port} is in use by another app. Choose another port.',
  'failed' => 'Couldn’t start on port ${access.port}. Choose another port.',
  _ => 'Off',
};
