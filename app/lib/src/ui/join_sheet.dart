// The Join sheet (docs/03 §4, Joining): a `cortexmd://` invite or password-reset link, opened
// from another app or pasted into Settings, asks "Join <host>?" (or, for a reset, "Choose a
// new password") with a password to set and this device's name. It says when joining stops
// syncing with another server. Signing in happens before the settings switch, so a used or
// expired code, or a password the server refuses, changes nothing.
import 'dart:io';

import 'package:flutter/material.dart';

import '../core/backend.dart';
import '../rust/api/people.dart';
import '../rust/api/settings.dart';
import '../state/workspace.dart';
import 'kit/buttons.dart';
import 'kit/popup.dart';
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
  const JoinSheet({super.key, required this.workspace, required this.link});

  final Workspace workspace;
  final JoinLink link;

  @override
  State<JoinSheet> createState() => _JoinSheetState();
}

class _JoinSheetState extends State<JoinSheet> {
  final _password = TextEditingController();
  final _deviceName = TextEditingController(text: _hostName());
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
    super.dispose();
  }

  // The server this device syncs with now, when it isn't the link's.
  String? get _leaving {
    final current = _current;
    final url = current?.url;
    if (current == null || !current.signedIn || url == null) return null;
    final host = Uri.tryParse(url)?.host ?? url;
    return host == widget.link.host ? null : host;
  }

  Future<void> _join() async {
    if (_busy) return;
    final name = _deviceName.text.trim();
    if (_password.text.isEmpty) {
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
      await widget.workspace.join(widget.link, _password.text, name);
      if (mounted) Navigator.of(context).pop();
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final leaving = _leaving;
    final reset = widget.link.reset;
    final host = widget.link.host;
    final words = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted);
    final heading = reset ? 'Choose a new password' : 'Join $host?';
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
              reset
                  ? 'Your account on $host gets this new password, and this device signs in '
                        'with it. Your other devices are signed out.'
                  : 'Choose the password for your account on the CortexMD server at $host. '
                        'This device signs in with it, and the pages you share there show in '
                        'the sidebar. Pages under This device stay here.',
              style: words,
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
            const SizedBox(height: Space.md),
            SettingsField(
              controller: _deviceName,
              label: 'This device’s name',
              onSubmitted: (_) => _join(),
            ),
            if (_failure != null) FailureLine(_failure!),
            const SizedBox(height: Space.xl),
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                LabelButton('Cancel', onPressed: () => Navigator.of(context).pop()),
                const SizedBox(width: Space.sm),
                LabelButton(
                  reset ? 'Save and sign in' : 'Join',
                  tone: ButtonTone.primary,
                  busy: _busy,
                  onPressed: _join,
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
