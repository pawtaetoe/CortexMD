// Settings → Advanced → Agent access (docs/02 §6; React's AgentAccessSettings): the local
// MCP endpoint agents on this device, such as Claude Code, use to read and edit notes: its
// switch, port and status, the client config to copy, and replacing its token. Desktop only,
// as a phone runs no endpoint.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart';
import '../../rust/api/agents.dart';
import '../../state/workspace.dart';
import '../confirm.dart';
import '../kit/buttons.dart';
import '../kit/app_switch.dart';
import '../kit/tokens.dart';
import 'settings_parts.dart';

const _minPort = 1024;
const _maxPort = 65535;

class AgentAccessSection extends StatefulWidget {
  const AgentAccessSection({super.key, required this.workspace});

  final Workspace workspace;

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
      note: 'Lets agents on this device, such as Claude Code, read and edit your notes.',
      children: [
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
          // Always there, so a note coming or going never shifts the section.
          Padding(
            padding: const EdgeInsets.only(top: Space.sm),
            child: Semantics(
              liveRegion: true,
              // Empty, it keeps the height of one line.
              child: Text(
                _note ?? '',
                style: TextStyle(
                  fontSize: Font.small,
                  color: _noteFailed ? palette.error : palette.muted,
                ),
              ),
            ),
          ),
        ],
      ],
    );
  }
}

String _status(AgentAccess access) => switch (access.status) {
  'running' => 'Running on port ${access.port}',
  'portInUse' => 'Port ${access.port} is in use by another app. Choose another port.',
  'failed' => 'Couldn’t start on port ${access.port}. Choose another port.',
  _ => 'Off',
};
