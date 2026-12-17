// Settings' Server sections (docs/06, docs/05 §6) over app-core's server commands: the
// address, then signing in with a password (or creating the admin of a new server), then,
// once signed in, the account and its devices. Agent tokens are here too, shown under
// Settings → Advanced; a new one shows once, until Done, and is never logged or kept.
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart';
import '../../rust/api/settings.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../confirm.dart';
import '../kit/motion.dart';
import '../kit/app_switch.dart';
import '../kit/tokens.dart';
import 'account_sections.dart';
import 'server_sign_in.dart';
import 'settings_parts.dart';

part 'agent_tokens_section.dart';
part 'server_account.dart';

class ServerSettings extends StatefulWidget {
  const ServerSettings({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<ServerSettings> createState() => _ServerSettingsState();
}

class _ServerSettingsState extends State<ServerSettings> {
  ServerState? _state;
  String? _failure;
  var _busy = false;
  final _address = TextEditingController();
  // The address Continue checked, so the sign-in step shows for it; null on the address step.
  String? _target;
  var _needsAdmin = false;

  Workspace get _workspace => widget.workspace;
  Backend get _backend => _workspace.backend;

  @override
  void initState() {
    super.initState();
    _workspace.joinLink.addListener(_joined);
    _address.addListener(_addressEdited);
    _read();
  }

  @override
  void dispose() {
    _workspace.joinLink.removeListener(_joined);
    _address.dispose();
    super.dispose();
  }

  // Editing the address after Continue goes back to the address step.
  void _addressEdited() {
    if (_target != null && _address.text.trim() != _target) setState(() => _target = null);
  }

  Future<void> _read() async {
    setState(() => _failure = null);
    try {
      _show(await _backend.serverState());
    } on Object catch (error) {
      if (!mounted) return;
      setState(() => _failure = 'Couldn’t read the server settings. ${failureWords(error)}');
    }
  }

  void _show(ServerState state) {
    if (!mounted) return;
    setState(() {
      _state = state;
      _address.text = state.url ?? _address.text;
    });
  }

  // Runs a server command; the server side opening or closing redraws the sidebar.
  Future<void> _run(Future<ServerState?> Function() command, {String? done}) async {
    setState(() {
      _busy = true;
      _failure = null;
    });
    try {
      final state = await command();
      if (state != null) _show(state);
      await _workspace.refreshTrees();
      if (done != null) _workspace.notices.say(done);
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _turn(bool on) => _run(
    () => _backend.setServer(
      enabled: on,
      url: _address.text.trim().isEmpty ? null : _address.text.trim(),
    ),
    done: on ? 'Server turned on.' : 'Server turned off. Pages under This device stay here.',
  );

  // An invite or sign-in link pasted as the address joins instead.
  static bool _isLink(String text) {
    final trimmed = text.trim();
    return trimmed.startsWith('cortexmd://') ||
        (Uri.tryParse(trimmed)?.queryParameters.containsKey('code') ?? false);
  }

  void _offerJoin() {
    try {
      _workspace.offerJoin(_address.text.trim());
      _address.text = _state?.url ?? '';
    } on Object catch (error) {
      setState(() => _failure = failureWords(error));
    }
  }

  // Joining from the sheet changes the server state shown here.
  void _joined() {
    if (_workspace.joinLink.value == null) _read();
  }

  void _saveAddress() => _run(
    () => _backend.setServer(enabled: true, url: _address.text.trim()),
    done: 'Server address saved.',
  );

  // Asks the server whether it has an admin yet, then shows how to sign in to it.
  Future<void> _continue() async {
    final url = _address.text.trim();
    if (url.isEmpty) {
      setState(() => _failure = 'Enter the server’s address first.');
      return;
    }
    setState(() {
      _busy = true;
      _failure = null;
    });
    try {
      final needsAdmin = await _backend.serverNeedsAdmin(url);
      if (mounted) {
        setState(() {
          _needsAdmin = needsAdmin;
          _target = url;
        });
      }
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _signedIn(ServerState state) async {
    if (!mounted) return;
    _show(state);
    setState(() => _target = null);
    await _workspace.refreshTrees();
    _workspace.notices.say('Signed in. Synced pages show in the sidebar.');
  }

  Future<void> _signOut(ServerState state) async {
    final sure = await confirm(
      context,
      title: 'Sign out of the server?',
      body:
          'This device stops syncing and its Synced pages leave the sidebar. Pages under This '
          'device stay. Sign in again with your password to come back.',
      action: 'Sign out',
    );
    if (!sure || !mounted) return;
    await _run(() => _backend.revokeDevice(state.deviceId!), done: 'Signed out of the server.');
    await _read();
  }

  @override
  Widget build(BuildContext context) {
    final state = _state;
    final palette = Palette.of(context);
    final signedIn = state != null && state.signedIn;
    final target = _target;
    void submitAddress() {
      if (_isLink(_address.text)) return _offerJoin();
      if (!signedIn) {
        _continue();
      } else if (state.enabled) {
        _saveAddress();
      } else {
        _turn(true);
      }
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SettingsSection(
          title: 'Server',
          note:
              'A CortexMD server keeps your pages on your other devices and lets you work on '
              'pages with others. Pages under This device never leave it.',
          children: [
            if (state == null && _failure == null)
              Text(
                'Reading…',
                style: TextStyle(fontSize: Font.ui, color: palette.muted),
              ),
            if (state != null) ...[
              if (signedIn) ...[
                SettingsRow(
                  label: 'Use a server',
                  detail: state.enabled
                      ? 'Connected as ${state.user ?? 'you'}${state.active ? '' : ', not syncing yet'}'
                      : 'Off',
                  child: AppSwitch(value: state.enabled, onChanged: _busy ? null : _turn),
                ),
                const SizedBox(height: Space.sm),
              ],
              Row(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  Expanded(
                    child: SettingsField(
                      controller: _address,
                      label: 'Server address',
                      hint: 'https://cortex.example.com',
                      keyboardType: TextInputType.url,
                      autofillHints: const [AutofillHints.url],
                      onSubmitted: (_) => submitAddress(),
                    ),
                  ),
                  ValueListenableBuilder<TextEditingValue>(
                    valueListenable: _address,
                    builder: (context, value, _) {
                      final button = _isLink(value.text)
                          ? LabelButton('Join…', tone: ButtonTone.primary, onPressed: _offerJoin)
                          : !signedIn
                          ? LabelButton(
                              'Continue',
                              tone: ButtonTone.primary,
                              busy: _busy,
                              onPressed: _continue,
                            )
                          : state.enabled
                          ? LabelButton('Save', busy: _busy, onPressed: _saveAddress)
                          : null;
                      if (button == null) return const SizedBox.shrink();
                      return Padding(
                        padding: const EdgeInsets.only(left: Space.sm),
                        child: button,
                      );
                    },
                  ),
                ],
              ),
              // The second step fades in at full height; nothing animates height.
              AnimatedSwitcher(
                duration: Motion.switchFor(context),
                switchInCurve: Motion.curve,
                switchOutCurve: Motion.curve,
                child: signedIn || target == null
                    ? const SizedBox.shrink()
                    : ServerSignIn(
                        key: ValueKey((target, _needsAdmin)),
                        workspace: _workspace,
                        url: target,
                        needsAdmin: _needsAdmin,
                        onSignedIn: _signedIn,
                      ),
              ),
              if (signedIn) ...[
                const SizedBox(height: Space.md),
                Align(
                  alignment: Alignment.centerLeft,
                  child: LabelButton(
                    'Sign out…',
                    busy: _busy,
                    onPressed: state.deviceId == null ? null : () => _signOut(state),
                  ),
                ),
              ],
            ],
            if (_failure != null) FailureLine(_failure!),
          ],
        ),
        if (signedIn && state.enabled) ...[
          _AccountSection(backend: _backend),
          _DevicesSection(workspace: _workspace, onSignedOut: _read),
          PeopleSection(workspace: _workspace),
        ],
      ],
    );
  }
}
