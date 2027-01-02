part of 'server_settings.dart';

class _AccountRows extends StatefulWidget {
  const _AccountRows({required this.backend, required this.after});

  final Backend backend;
  // The rows under the account's own, there whether or not it can be read.
  final List<Widget> after;

  @override
  State<_AccountRows> createState() => _AccountRowsState();
}

class _AccountRowsState extends State<_AccountRows> with Loads<_AccountRows, Account> {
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
    return SettingsRows([
      if (account != null) ...[
        _nameRow(account),
        SettingsRow(label: 'Email', child: SettingsValue(account.email)),
        SettingsRow(label: 'Role', child: SettingsValue(role)),
      ] else
        Column(crossAxisAlignment: CrossAxisAlignment.start, children: loadState(context)),
      ...widget.after,
    ]);
  }
}

class DevicesSettings extends StatelessWidget {
  const DevicesSettings({super.key, required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) => WhenSignedIn(
    workspace: workspace,
    toDo: 'see your devices',
    builder: (_, reread) => _Devices(workspace: workspace, onSignedOut: reread),
  );
}

class _Devices extends StatefulWidget {
  const _Devices({required this.workspace, required this.onSignedOut});

  final Workspace workspace;
  final VoidCallback onSignedOut;

  @override
  State<_Devices> createState() => _DevicesState();
}

class _DevicesState extends State<_Devices> with Loads<_Devices, List<DeviceEntry>> {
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

  // A device added meanwhile shows once the sheet closes.
  Future<void> _add() async {
    await showPanel<void>(context, (context) => AddDeviceSheet(backend: widget.workspace.backend));
    if (mounted) await reload();
  }

  @override
  Widget build(BuildContext context) {
    final devices = loaded;
    return SettingsSection(
      note:
          'The devices signed in to your account. Add a device gives a link that signs a new '
          'one in, with no address or password to type. Revoke one you no longer use.',
      children: [
        ...loadState(context),
        if (devices != null)
          SettingsRows([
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
          ]),
        if (devices != null) ...[
          const SizedBox(height: Space.sm),
          Align(
            alignment: Alignment.centerLeft,
            child: LabelButton('Add a device…', onPressed: _add),
          ),
        ],
      ],
    );
  }
}
