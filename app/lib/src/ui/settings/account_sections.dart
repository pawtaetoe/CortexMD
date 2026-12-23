// The account's parts beside Settings → Server (docs/03 §4, docs/06 §3): Forgot password,
// which emails a reset link, and People for the server's admin. An invite link shows once to
// copy and is never logged.
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart';
import '../../rust/api/people.dart';
import '../../rust/api/settings.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../confirm.dart';
import '../kit/popup.dart';
import '../kit/tokens.dart';
import 'settings_parts.dart';

// Copies `text`, telling screen readers `said`.
Future<void> copyAndSay(BuildContext context, String text, String said) async {
  await Clipboard.setData(ClipboardData(text: text));
  if (context.mounted) {
    SemanticsService.sendAnnouncement(View.of(context), said, Directionality.of(context));
  }
}

// Forgot password: the server emails a link that opens the Join sheet, which asks for a new
// password. It answers alike whether the address has an account.
class ForgotPassword extends StatefulWidget {
  const ForgotPassword({super.key, required this.workspace, required this.server, this.email = ''});

  final Workspace workspace;
  final String server;
  // The address typed for signing in, filled in to start with.
  final String email;

  @override
  State<ForgotPassword> createState() => _ForgotPasswordState();
}

class _ForgotPasswordState extends State<ForgotPassword> {
  late final _email = TextEditingController(text: widget.email);
  String? _said;
  String? _failure;
  var _busy = false;

  @override
  void dispose() {
    _email.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    final email = _email.text.trim();
    if (!email.contains('@')) {
      setState(() => _failure = 'Type the email address your account uses.');
      return;
    }
    setState(() {
      _busy = true;
      _failure = null;
      _said = null;
    });
    try {
      await widget.workspace.backend.people.signInByEmail(widget.server, email);
      final host = Uri.tryParse(widget.server)?.host ?? widget.server;
      if (mounted) {
        setState(
          () => _said =
              'If $email has an account on $host, a link to choose a new password is on its way. '
              'Open it on this device.',
        );
      }
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(height: Space.md),
        Text(
          'The server emails you a link to choose a new password. Your other devices are '
          'signed out.',
          style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
        ),
        const SizedBox(height: Space.sm),
        Row(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            Expanded(
              child: SettingsField(
                controller: _email,
                label: 'Email',
                hint: 'you@example.com',
                keyboardType: TextInputType.emailAddress,
                autofillHints: const [AutofillHints.email],
                onSubmitted: (_) => _send(),
              ),
            ),
            const SizedBox(width: Space.sm),
            LabelButton('Email me a link', tone: ButtonTone.primary, busy: _busy, onPressed: _send),
          ],
        ),
        if (_said != null)
          Padding(
            padding: const EdgeInsets.only(top: Space.sm),
            child: Semantics(
              liveRegion: true,
              child: Text(
                _said!,
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
            ),
          ),
        if (_failure != null) FailureLine(_failure!),
      ],
    );
  }
}

// People on the server, for its admin: badges, Invite, Send new invite, Make full user and
// Remove…, which needs the name typed.
class PeopleSection extends StatefulWidget {
  const PeopleSection({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<PeopleSection> createState() => _PeopleSectionState();
}

class _PeopleSectionState extends State<PeopleSection>
    with Loads<PeopleSection, (Account, List<ServerPerson>)> {
  final _name = TextEditingController();
  final _email = TextEditingController();
  // The invite just made, shown until Done.
  (String, PersonInvite)? _invite;
  String? _failure;
  var _busy = false;

  @override
  Future<(Account, List<ServerPerson>)> load() async {
    final account = await widget.workspace.backend.account();
    return (
      account,
      account.admin ? await widget.workspace.backend.people.serverPeople() : const <ServerPerson>[],
    );
  }

  @override
  void dispose() {
    _name.dispose();
    _email.dispose();
    super.dispose();
  }

  Future<void> _run(Future<void> Function() call) async {
    setState(() {
      _busy = true;
      _failure = null;
    });
    try {
      await call();
      await reload();
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _send() {
    final name = _name.text.trim();
    final email = _email.text.trim();
    if (name.isEmpty || !email.contains('@')) {
      setState(() => _failure = 'Give their name and email address.');
      return;
    }
    _run(() async {
      final invite = await widget.workspace.backend.people.invitePerson(name, email);
      if (!mounted) return;
      _name.clear();
      _email.clear();
      setState(() => _invite = (name, invite));
    });
  }

  void _reinvite(ServerPerson person) => _run(() async {
    final invite = await widget.workspace.backend.people.reinvitePerson(person.user);
    if (!mounted) return;
    setState(() => _invite = (person.name, invite));
  });

  void _promote(ServerPerson person) => _run(() async {
    await widget.workspace.backend.people.promotePerson(person.user);
    widget.workspace.notices.say('${person.name} is now a full user.');
  });

  Future<void> _remove(ServerPerson person) async {
    final sure = await confirmTyped(
      context,
      title: 'Remove ${person.name}?',
      body:
          'Their devices and agent tokens stop working, and they lose access to every page and '
          'space on this server.',
      action: 'Remove',
      name: person.name,
    );
    if (!sure) return;
    await _run(() async {
      await widget.workspace.backend.people.removePerson(person.user);
      widget.workspace.notices.say('Removed ${person.name}.');
    });
  }

  @override
  Widget build(BuildContext context) {
    final loaded = this.loaded;
    if (loaded != null && !loaded.$1.admin) return const SizedBox.shrink();
    final palette = Palette.of(context);
    final invite = _invite;
    return SettingsSection(
      title: 'People',
      note:
          'Everyone with an account on this server. Guests see only what’s shared with them. '
          '${loaded == null || loaded.$1.canEmail ? 'Invites go by email, with a link to copy too.' : 'This server can’t send email, so send each invite link yourself.'}',
      children: [
        ...loadState(context),
        if (invite != null)
          Container(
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
                    invite.$2.emailed
                        ? 'Emailed ${invite.$1} an invite. You can also send them this link.'
                        : 'Send ${invite.$1} this link. It works once.',
                    style: TextStyle(
                      fontSize: Font.ui,
                      fontWeight: FontWeight.w600,
                      color: palette.text,
                    ),
                  ),
                ),
                const SizedBox(height: Space.sm),
                SelectableText(
                  invite.$2.link,
                  style: TextStyle(fontSize: Font.ui, color: palette.text),
                ),
                const SizedBox(height: Space.md),
                Row(
                  children: [
                    LabelButton(
                      'Copy link',
                      tone: ButtonTone.primary,
                      onPressed: () => copyAndSay(context, invite.$2.link, 'Invite link copied'),
                    ),
                    const SizedBox(width: Space.sm),
                    LabelButton('Done', onPressed: () => setState(() => _invite = null)),
                  ],
                ),
              ],
            ),
          ),
        if (loaded != null)
          for (final person in loaded.$2)
            SettingsRow(
              label: [
                person.name,
                if (person.admin) '(Admin)',
                if (person.guest) '(Guest)',
              ].join(' '),
              detail: person.invitePending
                  ? '${person.email}, invite not yet used'
                  : '${person.email}, ${person.devices == 1 ? '1 device' : '${person.devices} devices'}',
              child: Builder(
                builder: (anchor) => LabelButton(
                  'More…',
                  onPressed: () => showMenuFrom(anchor, [
                    MenuEntry('Send new invite', () => _reinvite(person)),
                    if (person.guest) MenuEntry('Make full user', () => _promote(person)),
                    null,
                    MenuEntry('Remove…', () => _remove(person), destructive: true),
                  ]),
                ),
              ),
            ),
        const SizedBox(height: Space.md),
        Row(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            Expanded(
              child: SettingsField(controller: _name, label: 'Name'),
            ),
            const SizedBox(width: Space.sm),
            Expanded(
              child: SettingsField(
                controller: _email,
                label: 'Email',
                hint: 'alan@example.com',
                keyboardType: TextInputType.emailAddress,
                autofillHints: const [AutofillHints.email],
              ),
            ),
            const SizedBox(width: Space.sm),
            LabelButton('Invite', tone: ButtonTone.primary, busy: _busy, onPressed: _send),
          ],
        ),
        if (_failure != null) FailureLine(_failure!),
      ],
    );
  }
}
