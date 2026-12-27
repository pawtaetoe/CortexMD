// Settings → Server's second step (docs/03 §4, docs/06 §3): once the address answers, sign in
// with email and password, with Forgot password; or, while the server has no users yet,
// create its admin account. Passwords go to the server only, and are never logged or kept.
import 'dart:io';

import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/settings.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/motion.dart';
import '../kit/tokens.dart';
import '../left_edits.dart';
import 'account_sections.dart';
import 'settings_parts.dart';

class ServerSignIn extends StatefulWidget {
  const ServerSignIn({
    super.key,
    required this.workspace,
    required this.url,
    required this.needsAdmin,
    this.email,
    this.focusNow = false,
    required this.onSignedIn,
  });

  final Workspace workspace;
  final String url;
  // The server has no users yet, so this makes its admin.
  final bool needsAdmin;
  // The account being signed in again, so the password is the one thing left to type.
  final String? email;
  // Opened by something that sent the user here, so it takes the focus: the password when the
  // account is known, else the email.
  final bool focusNow;
  final ValueChanged<ServerState> onSignedIn;

  @override
  State<ServerSignIn> createState() => _ServerSignInState();
}

class _ServerSignInState extends State<ServerSignIn> {
  final _name = TextEditingController();
  late final _email = TextEditingController(text: widget.email);
  final _password = TextEditingController();
  final _emailFocus = FocusNode(debugLabel: 'email');
  final _passwordFocus = FocusNode(debugLabel: 'password');
  final _deviceName = TextEditingController(text: _hostName());
  String? _failure;
  var _busy = false;
  var _forgot = false;

  static String _hostName() {
    try {
      return Platform.localHostname;
    } on Object {
      return 'This computer';
    }
  }

  String get _host => Uri.tryParse(widget.url)?.host ?? widget.url;

  @override
  void initState() {
    super.initState();
    if (widget.focusNow) {
      final field = widget.email == null ? _emailFocus : _passwordFocus;
      WidgetsBinding.instance.addPostFrameCallback((_) => field.requestFocus());
    }
  }

  @override
  void dispose() {
    _name.dispose();
    _email.dispose();
    _password.dispose();
    _emailFocus.dispose();
    _passwordFocus.dispose();
    _deviceName.dispose();
    super.dispose();
  }

  // The first thing left empty, in words; null when all is filled in.
  String? _missing() {
    if (widget.needsAdmin && _name.text.trim().isEmpty) return 'Enter your name.';
    if (_email.text.trim().isEmpty) return 'Enter your email address.';
    if (_password.text.isEmpty) return 'Enter a password.';
    if (_deviceName.text.trim().isEmpty) {
      return 'Name this device, so you can tell it apart in Settings → Devices.';
    }
    return null;
  }

  Future<void> _submit() async {
    if (_busy) return;
    final missing = _missing();
    if (missing != null) {
      setState(() => _failure = missing);
      return;
    }
    setState(() {
      _busy = true;
      _failure = null;
    });
    final backend = widget.workspace.backend;
    try {
      final signedIn = widget.needsAdmin
          ? backend.createServerAdmin(
              url: widget.url,
              name: _name.text.trim(),
              email: _email.text.trim(),
              password: _password.text,
              deviceName: _deviceName.text.trim(),
            )
          : backend.signInToServer(
              url: widget.url,
              email: _email.text.trim(),
              password: _password.text,
              deviceName: _deviceName.text.trim(),
            );
      final state = await askAboutLeftEdits(context, backend, signedIn);
      if (state == null) return;
      _password.clear();
      widget.onSignedIn(state);
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final admin = widget.needsAdmin;
    final words = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted);
    const gap = SizedBox(height: Space.md);
    return AutofillGroup(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const SizedBox(height: Space.lg),
          Semantics(
            header: true,
            child: Text(
              admin ? 'Create the admin account' : 'Sign in to $_host',
              style: TextStyle(
                fontSize: Font.body,
                fontWeight: FontWeight.w600,
                color: palette.text,
              ),
            ),
          ),
          const SizedBox(height: Space.xs),
          Text(
            admin
                ? '$_host has no accounts yet. The first one runs it: it invites others and '
                      'resets their passwords.'
                : 'Use the email and password of your account there.',
            style: words,
          ),
          gap,
          if (admin) ...[
            SettingsField(
              controller: _name,
              label: 'Your name',
              autofocus: true,
              autofillHints: const [AutofillHints.name],
              onSubmitted: (_) => _submit(),
            ),
            gap,
          ],
          SettingsField(
            controller: _email,
            label: 'Email',
            hint: 'you@example.com',
            focusNode: _emailFocus,
            autofocus: !admin && !widget.focusNow,
            keyboardType: TextInputType.emailAddress,
            autofillHints: const [AutofillHints.email, AutofillHints.username],
            onSubmitted: (_) => _submit(),
          ),
          gap,
          PasswordField(
            controller: _password,
            label: admin ? 'Choose a password' : 'Password',
            focusNode: _passwordFocus,
            newPassword: admin,
            onSubmitted: (_) => _submit(),
          ),
          if (admin) ...[
            const SizedBox(height: Space.xs),
            Text(
              passwordAdvice,
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
          ],
          gap,
          SettingsField(
            controller: _deviceName,
            label: 'This device’s name',
            onSubmitted: (_) => _submit(),
          ),
          if (_failure != null) FailureLine(_failure!),
          gap,
          Row(
            children: [
              LabelButton(
                admin ? 'Create account' : 'Sign in',
                tone: ButtonTone.primary,
                busy: _busy,
                onPressed: _submit,
              ),
              if (!admin) ...[
                const SizedBox(width: Space.sm),
                LabelButton(
                  'Forgot password?',
                  onPressed: _busy ? null : () => setState(() => _forgot = !_forgot),
                ),
              ],
            ],
          ),
          Reveal(
            open: _forgot && !admin,
            child: ForgotPassword(
              workspace: widget.workspace,
              server: widget.url,
              email: _email.text.trim(),
            ),
          ),
        ],
      ),
    );
  }
}
