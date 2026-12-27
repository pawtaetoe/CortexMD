// The Join sheet (docs/03 §4, Joining): a `cortexmd://` invite or password-reset link, opened
// from another app or pasted into Settings, asks "Join <host>?" (or, for a reset, "Choose a
// new password") with a password to set and this device's name. A device link from another of
// the user's devices asks only for the name. Opened as Sign in with a code, it takes the
// server's address and the code that device shows instead of a link. It says when joining
// stops syncing with another server. Signing in happens before the settings switch, so a used
// or expired code, or a password the server refuses, changes nothing.
import 'dart:io';

import 'package:flutter/material.dart';

import '../core/backend.dart';
import '../rust/api/people.dart';
import '../rust/api/settings.dart';
import '../state/workspace.dart';
import 'kit/popup.dart';
import 'left_edits.dart';
import 'settings/settings_parts.dart';
import 'kit/tokens.dart';

// Shows the Join sheet whenever a link waits.
class JoinLayer extends StatefulWidget {
  const JoinLayer({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<JoinLayer> createState() => _JoinLayerState();
}

class _JoinLayerState extends State<JoinLayer> {
  var _showing = false;

  ValueNotifier<JoinLink?> get _link => widget.workspace.joinLink;

  @override
  void initState() {
    super.initState();
    _link.addListener(_arrived);
    WidgetsBinding.instance.addPostFrameCallback((_) => _arrived());
  }

  @override
  void dispose() {
    _link.removeListener(_arrived);
    super.dispose();
  }

  Future<void> _arrived() async {
    final link = _link.value;
    if (link == null || _showing || !mounted) return;
    _showing = true;
    await showPanel<void>(context, (context) => JoinSheet(workspace: widget.workspace, link: link));
    _showing = false;
    // Closing the sheet without joining leaves the link unused.
    if (_link.value == link) _link.value = null;
  }

  @override
  Widget build(BuildContext context) => const SizedBox.shrink();
}

class JoinSheet extends StatefulWidget {
  const JoinSheet({super.key, required this.workspace, required JoinLink this.link}) : server = '';

  // Sign in with a code: `server` is the address typed in Settings, if any, to start with.
  const JoinSheet.code({super.key, required this.workspace, this.server = ''}) : link = null;

  final Workspace workspace;
  final JoinLink? link;
  final String server;

  @override
  State<JoinSheet> createState() => _JoinSheetState();
}

class _JoinSheetState extends State<JoinSheet> {
  final _password = TextEditingController();
  final _deviceName = TextEditingController(text: _hostName());
  late final _server = TextEditingController(text: widget.server);
  final _code = TextEditingController();
  ServerState? _current;
  String? _failure;
  var _busy = false;

  static String _hostName() {
    try {
      return Platform.localHostname;
    } on Object {
      return 'This computer';
    }
  }

  @override
  void initState() {
    super.initState();
    _readCurrent();
  }

  Future<void> _readCurrent() async {
    try {
      final current = await widget.workspace.backend.serverState();
      if (mounted) setState(() => _current = current);
    } on Object {
      // Without the current server, the sheet just doesn't warn.
    }
  }

  @override
  void dispose() {
    _password.dispose();
    _deviceName.dispose();
    _server.dispose();
    _code.dispose();
    super.dispose();
  }

  // The server this device syncs with now, when it is signed in there and it isn't the
  // link's or, for a code, the typed one's.
  String? get _leaving {
    final current = _current;
    final url = current?.url;
    if (current == null || !current.signedIn || url == null) return null;
    final target = widget.link?.host ?? _typedHost;
    if (target == null) return null;
    final host = Uri.tryParse(url)?.host ?? url;
    return host == target ? null : host;
  }

  // Only a signed-in device can be warned, so only it rebuilds as the user types.
  void _typed() {
    if (_current?.signedIn ?? false) setState(() {});
  }

  String get _typedCode => _code.text.replaceAll(RegExp(r'\s'), '');

  // The link the typed server and code make, or a link pasted as the code.
  String _typedText() {
    final code = _typedCode;
    return code.startsWith('cortexmd://')
        ? code
        : Uri(
            scheme: 'cortexmd',
            host: 'join',
            queryParameters: {'server': _server.text.trim(), 'code': code, 'device': '1'},
          ).toString();
  }

  // What the typed server and code still lack, or null once both are there.
  String? get _missing {
    final code = _typedCode;
    if (!code.startsWith('cortexmd://') && _server.text.trim().isEmpty) {
      return 'Enter the server’s address first.';
    }
    return code.isEmpty ? 'Enter the code from your other device.' : null;
  }

  // The host the typed server and code sign in to; null while they don't read as a link.
  String? get _typedHost {
    if (_missing != null) return null;
    try {
      return widget.workspace.backend.people.readJoinLink(_typedText()).host;
    } on Object {
      return null;
    }
  }

  // The device link the typed server and code make, or a device link pasted as the code;
  // null, with the failure shown, when they can't be used.
  JoinLink? _typedLink() {
    final missing = _missing;
    if (missing != null) {
      setState(() => _failure = missing);
      return null;
    }
    try {
      final link = widget.workspace.backend.people.readJoinLink(_typedText());
      if (link.device) return link;
      setState(
        () => _failure =
            'That link isn’t from Add a device. Paste it as the server address in Settings → '
            'Server instead.',
      );
    } on Object catch (error) {
      setState(() => _failure = failureWords(error));
    }
    return null;
  }

  Future<void> _join() async {
    if (_busy) return;
    final link = widget.link ?? _typedLink();
    if (link == null) return;
    final name = _deviceName.text.trim();
    final needsPassword = !link.device;
    if (needsPassword && _password.text.isEmpty) {
      setState(() => _failure = 'Choose a password first.');
      return;
    }
    if (name.isEmpty) {
      setState(
        () => _failure = 'Name this device, so you can tell it apart in Settings → Devices.',
      );
      return;
    }
    setState(() {
      _busy = true;
      _failure = null;
    });
    try {
      final workspace = widget.workspace;
      await workspace.join(
        link,
        needsPassword ? _password.text : '',
        name,
        ask: (joining) => askAboutLeftEdits(context, workspace.backend, joining),
      );
      if (mounted && panelOpen(context)) Navigator.of(context).pop();
    } on Object catch (error) {
      if (mounted && panelOpen(context)) {
        setState(() => _failure = failureWords(error));
      } else {
        widget.workspace.notices.error('Couldn’t sign in. ${failureWords(error)}');
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final leaving = _leaving;
    final link = widget.link;
    if (link == null) {
      return _sheet(
        heading: 'Sign in with a code',
        about:
            'On a device that’s already signed in, open Settings → Server → Devices and choose '
            'Add a device. Enter the server address and code it shows.',
        leaving: leaving,
        fields: [
          SettingsField(
            controller: _server,
            label: 'Server address',
            hint: 'https://cortex.example.com',
            keyboardType: TextInputType.url,
            autofillHints: const [AutofillHints.url],
            autofocus: widget.server.isEmpty,
            onChanged: (_) => _typed(),
            onSubmitted: (_) => _join(),
          ),
          const SizedBox(height: Space.md),
          SettingsField(
            controller: _code,
            label: 'Code',
            hint: 'ABCDE-FGHJK',
            monospace: true,
            autofocus: widget.server.isNotEmpty,
            onChanged: (_) => _typed(),
            onSubmitted: (_) => _join(),
          ),
        ],
        action: 'Sign in',
      );
    }
    final host = link.host;
    if (link.device) {
      return _sheet(
        heading: 'Sign in to $host?',
        about:
            'This link signs this device in to an account on $host, with no password to type, '
            'and that account’s synced pages show in the sidebar. Pages under This device '
            'stay here.',
        leaving: leaving,
        fields: const [],
        action: 'Sign in',
      );
    }
    final reset = link.reset;
    return _sheet(
      heading: reset ? 'Choose a new password' : 'Join $host?',
      about: reset
          ? 'Your account on $host gets this new password, and this device signs in '
                'with it. Your other devices are signed out.'
          : 'Choose the password for your account on the CortexMD server at $host. '
                'This device signs in with it, and the pages you share there show in '
                'the sidebar. Pages under This device stay here.',
      leaving: leaving,
      fields: [
        AutofillGroup(
          child: PasswordField(
            controller: _password,
            label: reset ? 'New password' : 'Choose a password',
            newPassword: true,
            onSubmitted: (_) => _join(),
          ),
        ),
        const SizedBox(height: Space.xs),
        Text(
          passwordAdvice,
          style: TextStyle(fontSize: Font.small, color: palette.muted),
        ),
      ],
      action: reset ? 'Save and sign in' : 'Join',
    );
  }

  // The sheet: `about` under the heading, the warning when this device leaves another server,
  // `fields`, then this device's name and the footer.
  Widget _sheet({
    required String heading,
    required String about,
    String? leaving,
    required List<Widget> fields,
    required String action,
  }) {
    final palette = Palette.of(context);
    return PanelCard(
      label: heading,
      width: 460,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading(heading, onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.sm),
            Text(
              about,
              style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
            ),
            if (leaving != null) ...[
              const SizedBox(height: Space.md),
              Container(
                padding: const EdgeInsets.all(Space.md),
                decoration: BoxDecoration(
                  color: palette.codeFill,
                  borderRadius: BorderRadius.circular(Space.radius),
                  border: Border.all(color: palette.attention),
                ),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Icon(Icons.warning_amber_rounded, size: 16, color: palette.attention),
                    const SizedBox(width: Space.sm),
                    Expanded(
                      child: Text(
                        'This device stops syncing with $leaving. Its pages there stay on that '
                        'server.',
                        style: TextStyle(fontSize: Font.ui, height: 1.45, color: palette.text),
                      ),
                    ),
                  ],
                ),
              ),
            ],
            const SizedBox(height: Space.lg),
            ...fields,
            if (fields.isNotEmpty) const SizedBox(height: Space.md),
            SettingsField(
              controller: _deviceName,
              label: 'This device’s name',
              onSubmitted: (_) => _join(),
            ),
            if (_failure != null) FailureLine(_failure!),
            const SizedBox(height: Space.xl),
            PanelFooter(action: action, onAction: _join, busy: _busy),
          ],
        ),
      ),
    );
  }
}
