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
import '../kit/tokens.dart';
import 'account_sections.dart';
import 'server_sign_in.dart';
import 'settings_parts.dart';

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
                  child: Switch(
                    value: state.enabled,
                    onChanged: _busy ? null : _turn,
                    activeTrackColor: palette.accentFill,
                  ),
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

class _AccountSection extends StatefulWidget {
  const _AccountSection({required this.backend});

  final Backend backend;

  @override
  State<_AccountSection> createState() => _AccountSectionState();
}

class _AccountSectionState extends State<_AccountSection> with Loads<_AccountSection, Account> {
  // The name being typed; null while it shows read-only.
  TextEditingController? _editing;
  // Keeps the field focused after a refusal, so the name can be fixed or Esc'd.
  final _nameFocus = FocusNode();
  String? _nameFailure;
  var _saving = false;

  @override
  Future<Account> load() => widget.backend.account();

  @override
  void dispose() {
    _editing?.dispose();
    _nameFocus.dispose();
    super.dispose();
  }

  void _edit(String name) {
    setState(() {
      _nameFailure = null;
      _editing = TextEditingController(text: name)
        ..selection = TextSelection(baseOffset: 0, extentOffset: name.length);
    });
  }

  void _cancel() {
    final editing = _editing;
    setState(() {
      _editing = null;
      _nameFailure = null;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) => editing?.dispose());
  }

  Future<void> _save() async {
    final editing = _editing;
    if (editing == null || _saving) return;
    final name = editing.text.trim();
    if (name.isEmpty) {
      setState(() => _nameFailure = 'Enter your name.');
      return;
    }
    if (name == loaded?.name) return _cancel();
    setState(() {
      _saving = true;
      _nameFailure = null;
    });
    try {
      final account = await widget.backend.renameAccount(name);
      if (!mounted) return;
      setState(() => loaded = account);
      _cancel();
      SemanticsService.sendAnnouncement(View.of(context), 'Name saved', Directionality.of(context));
    } on Object catch (error) {
      if (!mounted) return;
      setState(() => _nameFailure = failureWords(error));
      _nameFocus.requestFocus();
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Widget _nameRow(Account account) {
    final editing = _editing;
    if (editing == null) {
      return SettingsRow(
        label: 'Name',
        detail: 'What others see beside your comments and shares.',
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 240),
              child: SettingsValue(account.name),
            ),
            const SizedBox(width: Space.sm),
            LabelButton('Edit', onPressed: () => _edit(account.name)),
          ],
        ),
      );
    }
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.sm),
      child: CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): _cancel},
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                Expanded(
                  child: SettingsField(
                    controller: editing,
                    focusNode: _nameFocus,
                    label: 'Name',
                    autofocus: true,
                    maxLength: 64,
                    onSubmitted: (_) => _save(),
                  ),
                ),
                const SizedBox(width: Space.sm),
                LabelButton('Save', tone: ButtonTone.primary, busy: _saving, onPressed: _save),
                const SizedBox(width: Space.sm),
                LabelButton('Cancel', onPressed: _saving ? null : _cancel),
              ],
            ),
            if (_nameFailure != null) FailureLine(_nameFailure!),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final account = loaded;
    final role = account == null
        ? ''
        : account.admin
        ? 'Admin'
        : account.guest
        ? 'Guest'
        : 'Member';
    return SettingsSection(
      title: 'Account',
      children: [
        ...loadState(context),
        if (account != null) ...[
          _nameRow(account),
          SettingsRow(label: 'Email', child: SettingsValue(account.email)),
          SettingsRow(label: 'Role', child: SettingsValue(role)),
        ],
      ],
    );
  }
}

class _DevicesSection extends StatefulWidget {
  const _DevicesSection({required this.workspace, required this.onSignedOut});

  final Workspace workspace;
  final VoidCallback onSignedOut;

  @override
  State<_DevicesSection> createState() => _DevicesSectionState();
}

class _DevicesSectionState extends State<_DevicesSection>
    with Loads<_DevicesSection, List<DeviceEntry>> {
  String? _revoking;

  @override
  Future<List<DeviceEntry>> load() => widget.workspace.backend.devices();

  Future<void> _revoke(DeviceEntry device) async {
    final sure = await confirm(
      context,
      title: device.current ? 'Sign this device out?' : 'Revoke ${device.name}?',
      body: device.current
          ? 'This device stops syncing. Pages under This device stay.'
          : '${device.name} stops syncing and has to sign in again to come back.',
      action: device.current ? 'Sign out' : 'Revoke',
    );
    if (!sure || !mounted) return;
    setState(() => _revoking = device.deviceId);
    try {
      await widget.workspace.backend.revokeDevice(device.deviceId);
      widget.workspace.notices.say(
        device.current ? 'Signed out of the server.' : 'Revoked ${device.name}.',
      );
      if (device.current) {
        await widget.workspace.refreshTrees();
        widget.onSignedOut();
      } else {
        await reload();
      }
    } on Object catch (error) {
      widget.workspace.notices.error('Couldn’t revoke ${device.name}. ${failureWords(error)}');
    } finally {
      if (mounted) setState(() => _revoking = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    final devices = loaded;
    return SettingsSection(
      title: 'Devices',
      note:
          'The devices signed in to your account. To add one, sign in on it with your email '
          'and password. Revoke one you no longer use.',
      children: [
        ...loadState(context),
        if (devices != null)
          for (final device in devices)
            SettingsRow(
              label: device.current ? '${device.name} (this device)' : device.name,
              detail: device.lastSeenAt != null
                  ? 'Last seen ${dateOf(context, device.lastSeenAt!)}'
                  : 'Added ${dateOf(context, device.createdAt)}',
              child: LabelButton(
                device.current ? 'Sign out…' : 'Revoke…',
                busy: _revoking == device.deviceId,
                onPressed: () => _revoke(device),
              ),
            ),
      ],
    );
  }
}

class AgentTokensSection extends StatefulWidget {
  const AgentTokensSection({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<AgentTokensSection> createState() => _AgentTokensSectionState();
}

class _AgentTokensSectionState extends State<AgentTokensSection>
    with Loads<AgentTokensSection, List<AgentTokenEntry>> {
  final _name = TextEditingController();
  // The token just made, shown once until Done; never kept beyond this view.
  NewAgentToken? _made;
  var _creating = false;
  String? _revoking;
  String? _createFailure;

  @override
  Future<List<AgentTokenEntry>> load() => widget.workspace.backend.agentTokens();

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    final name = _name.text.trim();
    if (name.isEmpty) {
      setState(() => _createFailure = 'Name the token first, such as the agent that will use it.');
      return;
    }
    setState(() {
      _creating = true;
      _createFailure = null;
    });
    try {
      final made = await widget.workspace.backend.createAgentToken(name);
      _name.clear();
      if (mounted) setState(() => _made = made);
      await reload();
    } on Object catch (error) {
      if (mounted) setState(() => _createFailure = failureWords(error));
    } finally {
      if (mounted) setState(() => _creating = false);
    }
  }

  Future<void> _revoke(AgentTokenEntry token) async {
    final sure = await confirm(
      context,
      title: 'Revoke ${token.name}?',
      body: 'Agents using this token lose access at once.',
      action: 'Revoke',
    );
    if (!sure || !mounted) return;
    setState(() => _revoking = token.id);
    try {
      await widget.workspace.backend.revokeAgentToken(token.id);
      widget.workspace.notices.say('Revoked ${token.name}.');
      await reload();
    } on Object catch (error) {
      widget.workspace.notices.error('Couldn’t revoke ${token.name}. ${failureWords(error)}');
    } finally {
      if (mounted) setState(() => _revoking = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final tokens = loaded;
    final made = _made;
    return SettingsSection(
      title: 'Agent tokens',
      note: 'Tokens let AI agents read and write your Synced pages through the server.',
      children: [
        if (made != null) _MadeToken(made: made, onDone: () => setState(() => _made = null)),
        ...loadState(context),
        if (tokens != null && tokens.isEmpty)
          Text(
            'No agent tokens yet.',
            style: TextStyle(fontSize: Font.ui, color: palette.muted),
          ),
        if (tokens != null)
          for (final token in tokens)
            SettingsRow(
              label: token.name,
              detail:
                  'Created ${dateOf(context, token.createdAt)}'
                  '${token.lastUsedAt != null ? ', last used ${dateOf(context, token.lastUsedAt!)}' : ', never used'}',
              child: LabelButton(
                'Revoke…',
                busy: _revoking == token.id,
                onPressed: () => _revoke(token),
              ),
            ),
        const SizedBox(height: Space.md),
        Row(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            Expanded(
              child: SettingsField(
                controller: _name,
                label: 'New token’s name',
                hint: 'Research agent',
                onSubmitted: (_) => _create(),
              ),
            ),
            const SizedBox(width: Space.sm),
            LabelButton(
              'Create token',
              tone: ButtonTone.primary,
              busy: _creating,
              onPressed: _create,
            ),
          ],
        ),
        if (_createFailure != null) FailureLine(_createFailure!),
      ],
    );
  }
}

class _MadeToken extends StatelessWidget {
  const _MadeToken({required this.made, required this.onDone});

  final NewAgentToken made;
  final VoidCallback onDone;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      margin: const EdgeInsets.only(bottom: Space.md),
      padding: const EdgeInsets.all(Space.md),
      decoration: BoxDecoration(
        color: palette.codeFill,
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.accent),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Semantics(
            liveRegion: true,
            child: Text(
              'Copy ${made.name}’s token now. It won’t show again.',
              style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text),
            ),
          ),
          const SizedBox(height: Space.sm),
          SelectableText(
            made.token,
            style: TextStyle(
              fontFamily: Font.mono,
              fontFamilyFallback: Font.monoFallback,
              fontSize: Font.ui,
              color: palette.text,
            ),
          ),
          const SizedBox(height: Space.md),
          Row(
            children: [
              LabelButton(
                'Copy token',
                tone: ButtonTone.primary,
                onPressed: () async {
                  await Clipboard.setData(ClipboardData(text: made.token));
                  if (context.mounted) {
                    SemanticsService.sendAnnouncement(
                      View.of(context),
                      'Token copied',
                      Directionality.of(context),
                    );
                  }
                },
              ),
              const SizedBox(width: Space.sm),
              LabelButton('Done', onPressed: onDone),
            ],
          ),
        ],
      ),
    );
  }
}
