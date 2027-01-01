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
import '../kit/copy_button.dart';
import '../confirm.dart';
import '../join_sheet.dart';
import '../kit/motion.dart';
import '../layout.dart';
import '../left_edits.dart';
import '../kit/app_switch.dart';
import '../kit/popup.dart';
import '../kit/tokens.dart';
import 'account_sections.dart';
import 'add_device_sheet.dart';
import 'server_sign_in.dart';
import 'settings_parts.dart';

part 'agent_tokens_section.dart';
part 'server_account.dart';

class ServerSettings extends StatefulWidget {
  const ServerSettings({super.key, required this.workspace, this.signIn, this.onState});

  final Workspace workspace;
  // Fires when something asks for the sign-in form while this device is already signed in, as
  // when the server stopped taking its sign-in.
  final Listenable? signIn;
  // Called with the server's state each time it is read or changed here.
  final ValueChanged<ServerState>? onState;

  @override
  State<ServerSettings> createState() => _ServerSettingsState();
}

class _ServerSettingsState extends State<ServerSettings> with RunsBusy<ServerSettings> {
  ServerState? _state;
  final _address = TextEditingController();
  // The address Continue checked, so the sign-in step shows for it; null on the address step.
  String? _target;
  var _needsAdmin = false;
  // The sign-in form shows for an account already signed in, with its password to type.
  var _again = false;
  // The form was asked for before the server's state was read.
  var _wantsAgain = false;

  Workspace get _workspace => widget.workspace;
  Backend get _backend => _workspace.backend;

  @override
  void initState() {
    super.initState();
    _workspace.joinLink.addListener(_joined);
    widget.signIn?.addListener(_askSignIn);
    _address.addListener(_addressEdited);
    _read();
  }

  @override
  void dispose() {
    _workspace.joinLink.removeListener(_joined);
    widget.signIn?.removeListener(_askSignIn);
    _address.dispose();
    super.dispose();
  }

  void _askSignIn() {
    _wantsAgain = true;
    _openSignIn();
  }

  // Opens the sign-in form for the address already set, once the server's state is known.
  void _openSignIn() {
    final url = _state?.url;
    if (!_wantsAgain || _state == null) return;
    _wantsAgain = false;
    if (url == null) return;
    setState(() {
      _target = url;
      _needsAdmin = false;
      _again = true;
    });
  }

  // Editing the address after Continue goes back to the address step.
  void _addressEdited() {
    if (_target != null && _address.text.trim() != _target) setState(() => _target = null);
  }

  Future<void> _read() async {
    if (!mounted) return;
    setState(() => failure = null);
    try {
      _show(await _backend.serverState());
    } on Object catch (error) {
      if (!mounted) return;
      setState(() => failure = 'Couldn’t read the server settings. ${failureWords(error)}');
    }
  }

  void _show(ServerState state) {
    if (!mounted) return;
    setState(() {
      _state = state;
      _address.text = state.url ?? _address.text;
    });
    widget.onState?.call(state);
    _openSignIn();
  }

  // Runs a server command; the server side opening or closing redraws the sidebar. Null when
  // it changed nothing, so the address goes back to the one set.
  Future<void> _run(Future<ServerState?> Function() command, {String? done}) async {
    await runBusy(() async {
      final state = await command();
      if (state == null) return _read();
      _show(state);
      await _workspace.refreshTrees();
      if (done != null) _workspace.notices.say(done);
    });
  }

  Future<ServerState?> _set(bool enabled, String? url) =>
      askAboutLeftEdits(context, _backend, _backend.setServer(enabled: enabled, url: url));

  Future<void> _turn(bool on) => _run(
    () => _set(on, _address.text.trim().isEmpty ? null : _address.text.trim()),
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
      setState(() => failure = failureWords(error));
    }
  }

  // Joining from the sheet changes the server state shown here.
  void _joined() {
    if (_workspace.joinLink.value == null) _read();
  }

  // Signs in with a code from another of the user's devices; the sheet says how it went.
  Future<void> _signInWithCode() async {
    final typed = _address.text.trim();
    await showPanel<void>(
      context,
      (context) => JoinSheet.code(workspace: _workspace, server: _isLink(typed) ? '' : typed),
    );
    if (!mounted) return;
    setState(() => _target = null);
    await _read();
  }

  Future<void> _saveAddress() =>
      _run(() => _set(true, _address.text.trim()), done: 'Server address saved.');

  // Asks the server whether it has an admin yet, then shows how to sign in to it.
  Future<void> _continue() async {
    final url = _address.text.trim();
    if (url.isEmpty) {
      setState(() => failure = 'Enter the server’s address first.');
      return;
    }
    await runBusy(() async {
      final needsAdmin = await _backend.serverNeedsAdmin(url);
      if (mounted) {
        setState(() {
          _needsAdmin = needsAdmin;
          _target = url;
        });
      }
    });
  }

  Future<void> _signedIn(ServerState state) async {
    if (!mounted) return;
    _show(state);
    setState(() {
      _target = null;
      _again = false;
    });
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
    Future<void> submitAddress() async {
      if (_isLink(_address.text)) return _offerJoin();
      if (!signedIn) {
        await _continue();
      } else if (state.enabled) {
        await _saveAddress();
      } else {
        await _turn(true);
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
            if (state == null && failure == null)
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
                  child: AppSwitch(value: state.enabled, onChanged: busy ? null : _turn),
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
                              busy: busy,
                              onPressed: _continue,
                            )
                          : state.enabled
                          ? LabelButton('Save', busy: busy, onPressed: _saveAddress)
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
              if (!signedIn) ...[
                const SizedBox(height: Space.sm),
                Align(
                  alignment: Alignment.centerLeft,
                  child: LabelButton('Sign in with a code…', onPressed: _signInWithCode),
                ),
              ],
              // The second step fades in at full height; nothing animates height.
              AnimatedSwitcher(
                duration: Motion.switchFor(context),
                switchInCurve: Motion.curve,
                switchOutCurve: Motion.curve,
                child: (signedIn && !_again) || target == null
                    ? const SizedBox.shrink()
                    : ServerSignIn(
                        key: ValueKey((target, _needsAdmin)),
                        workspace: _workspace,
                        url: target,
                        needsAdmin: _needsAdmin,
                        // Signing in again is as the same account, so only its password is new.
                        email: _again && (state.user?.contains('@') ?? false) ? state.user : null,
                        focusNow: _again,
                        onSignedIn: _signedIn,
                      ),
              ),
              if (signedIn) ...[
                const SizedBox(height: Space.md),
                Align(
                  alignment: Alignment.centerLeft,
                  child: LabelButton(
                    'Sign out…',
                    busy: busy,
                    onPressed: state.deviceId == null ? null : () => _signOut(state),
                  ),
                ),
              ],
            ],
            // Until the state is read, nothing else shows, so the failure offers to read again.
            if (failure case final failure?)
              state == null ? FailureRetry(failure, onRetry: _read) : FailureLine(failure),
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
