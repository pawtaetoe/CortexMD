// The Share dialog's Public link part (docs/06 §10): the page's links and those of pages
// above it, each with Copy (on the device that made it) or New code, its settings, and Revoke
// behind a confirm; Copy link, which makes the first link and copies it; and a form for a
// new link. The address shows once, then only Copy gives it.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../rust/api/sharing.dart';
import '../../state/share_state.dart';
import '../../state/notices.dart';
import '../kit/app_checkbox.dart';
import '../kit/buttons.dart';
import '../confirm.dart';
import '../kit/menu_button.dart';
import '../kit/popup.dart';
import '../settings/settings_parts.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'share_dialog.dart';

const _scopes = [('anyone', 'Anyone with the link'), ('invited', 'Invited people only')];
const _day = 86400;
const _expiries = [(0, 'Never'), (1, '1 day'), (7, '7 days'), (30, '30 days')];

int? _expiryIn(int days) =>
    days == 0 ? null : DateTime.now().millisecondsSinceEpoch ~/ 1000 + days * _day;

class LinkSection extends StatelessWidget {
  const LinkSection({super.key, required this.share, required this.notices});

  final ShareState share;
  final Notices notices;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<PageLinkList?>(
      valueListenable: share.links,
      builder: (context, list, _) {
        if (list == null) return const Skeleton(label: 'Reading links', rows: 2);
        if (!list.available) {
          return Text(
            'Public links need your server reachable from the internet on your own domain, '
            'and turned on by its admin. Invites still work.',
            style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
          );
        }
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            ValueListenableBuilder<ShownAddress?>(
              valueListenable: share.address,
              builder: (context, shown, _) => shown == null
                  ? const SizedBox.shrink()
                  : CopyBox(
                      words: 'The link’s address shows only now. Copy works later on this device.',
                      value: shown.url,
                      notices: notices,
                    ),
            ),
            for (final link in list.links)
              _LinkRow(key: ValueKey(link.id), link: link, share: share, notices: notices),
            const SizedBox(height: Space.sm),
            // Pages above this one share their links down, so only its own count here.
            if (!list.links.any((link) => link.viaTitle == null))
              _CopyLink(share: share, notices: notices),
            _NewLink(share: share),
          ],
        );
      },
    );
  }
}

// With no link of its own, one button makes the default link and copies it.
class _CopyLink extends StatelessWidget {
  const _CopyLink({required this.share, required this.notices});

  final ShareState share;
  final Notices notices;

  Future<void> _copy() async {
    final url = await share.makeDefaultLink();
    if (url == null) return;
    await Clipboard.setData(ClipboardData(text: url));
    notices.say('Copied the link. Anyone who has it can read this page.');
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          ValueListenableBuilder<bool>(
            valueListenable: share.busy,
            builder: (context, busy, _) =>
                LabelButton('Copy link', tone: ButtonTone.primary, busy: busy, onPressed: _copy),
          ),
          const SizedBox(height: Space.xs),
          Text(
            'Makes a link that lets anyone who has it read this page.',
            style: TextStyle(fontSize: Font.small, color: palette.muted),
          ),
        ],
      ),
    );
  }
}

String _summary(BuildContext context, PublicLink link) {
  final words = MaterialLocalizations.of(context);
  final expires = link.expiresAt;
  return [
    if (link.scope == 'invited') 'Invited people only' else 'Anyone with the link',
    if (link.password) 'password',
    if (expires != null)
      'until ${words.formatMediumDate(DateTime.fromMillisecondsSinceEpoch(expires * 1000))}',
    if (!link.active) 'not working',
  ].join(', ');
}

class _LinkRow extends StatefulWidget {
  const _LinkRow({super.key, required this.link, required this.share, required this.notices});

  final PublicLink link;
  final ShareState share;
  final Notices notices;

  @override
  State<_LinkRow> createState() => _LinkRowState();
}

class _LinkRowState extends State<_LinkRow> {
  var _open = false;

  PublicLink get _link => widget.link;

  Future<void> _copy() async {
    final url = await widget.share.copyable(_link);
    if (url == null) return;
    await Clipboard.setData(ClipboardData(text: url));
    widget.notices.say('Copied the link.');
  }

  Future<void> _newCode() async {
    final sure = await confirm(
      context,
      title: 'Give this link a new code?',
      body: 'The old address stops working. Anyone who has it will need the new one.',
      action: 'New code',
    );
    if (sure) await widget.share.newCode(_link);
  }

  Future<void> _revoke() async {
    final sure = await confirm(
      context,
      title: 'Revoke this link?',
      body: 'Anyone opening it sees “This link no longer works”. This can’t be undone.',
      action: 'Revoke',
    );
    if (sure) await widget.share.revoke(_link);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final via = _link.viaTitle;
    final level = levelName(linkLevels, _link.level);
    final name = _link.name;
    return Container(
      margin: const EdgeInsets.only(bottom: Space.sm),
      padding: const EdgeInsets.all(Space.md),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      name == null ? level : '$level, $name',
                      style: TextStyle(fontSize: Font.ui, color: palette.text),
                    ),
                    Text(
                      via == null ? _summary(context, _link) : 'On “$via”, a page above this one',
                      style: TextStyle(fontSize: Font.small, color: palette.muted),
                    ),
                  ],
                ),
              ),
              if (via == null) ...[
                if (_link.copyable)
                  LabelButton('Copy', onPressed: _copy)
                else
                  LabelButton('New code', onPressed: _newCode),
                const SizedBox(width: Space.xs),
                LabelButton(
                  _open ? 'Done' : 'Settings',
                  onPressed: () => setState(() => _open = !_open),
                ),
              ],
            ],
          ),
          if (_open && via == null) ...[
            const SizedBox(height: Space.md),
            _LinkSettings(link: _link, share: widget.share),
            const SizedBox(height: Space.md),
            Row(
              children: [
                if (_link.copyable) LabelButton('New code', onPressed: _newCode),
                const Spacer(),
                LabelButton('Revoke', tone: ButtonTone.destructive, onPressed: _revoke),
              ],
            ),
          ],
        ],
      ),
    );
  }
}

class _LinkSettings extends StatefulWidget {
  const _LinkSettings({required this.link, required this.share});

  final PublicLink link;
  final ShareState share;

  @override
  State<_LinkSettings> createState() => _LinkSettingsState();
}

class _LinkSettingsState extends State<_LinkSettings> {
  late final _name = TextEditingController(text: widget.link.name ?? '');
  final _password = TextEditingController();

  @override
  void dispose() {
    _name.dispose();
    _password.dispose();
    super.dispose();
  }

  PublicLink get _link => widget.link;

  // A custom name needs a password or invited scope, as a name alone can be guessed.
  bool get _canName => _link.password || _link.scope == 'invited';

  void _change(LinkChange change) => widget.share.update(_link, change);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final hint = TextStyle(fontSize: Font.small, height: 1.5, color: palette.muted);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        LinkChoice<String>(
          label: 'Link level',
          values: linkLevels,
          chosen: _link.level,
          onChosen: (level) => _change(linkChange(level: level)),
        ),
        const SizedBox(height: Space.sm),
        LinkChoice<String>(
          label: 'Who the link opens for',
          values: _scopes,
          chosen: _link.scope,
          onChosen: (scope) => _change(linkChange(scope: scope)),
        ),
        const SizedBox(height: Space.sm),
        Row(
          children: [
            Text(
              'Expires',
              style: TextStyle(fontSize: Font.ui, color: palette.text),
            ),
            const SizedBox(width: Space.sm),
            MenuButton(
              _link.expiresAt == null ? 'Never' : 'Change',
              entries: [
                for (final (days, words) in _expiries)
                  MenuEntry(
                    words,
                    () => _change(linkChange(setExpiry: true, expiresAt: _expiryIn(days))),
                  ),
              ],
            ),
          ],
        ),
        // Previews stay off, and hidden, on password and invite-only links.
        if (!_link.password && _link.scope != 'invited')
          AppCheckboxRow(
            value: _link.showPreview,
            onChanged: (on) => _change(linkChange(showPreview: on)),
            label: 'Show preview',
            detail: 'The title and first lines appear when the link is pasted in a chat.',
          ),
        const SizedBox(height: Space.sm),
        Row(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            Expanded(
              child: SettingsField(
                controller: _password,
                obscure: true,
                label: _link.password ? 'New password' : 'Password (optional)',
              ),
            ),
            const SizedBox(width: Space.sm),
            LabelButton(
              'Set',
              onPressed: () {
                final words = _password.text;
                if (words.isEmpty) return;
                _password.clear();
                _change(linkChange(setPassword: true, password: words));
              },
            ),
            if (_link.password) ...[
              const SizedBox(width: Space.xs),
              LabelButton('Remove', onPressed: () => _change(linkChange(setPassword: true))),
            ],
          ],
        ),
        if (_link.password)
          Padding(
            padding: const EdgeInsets.only(top: Space.xs),
            child: Text(
              'Anyone who has the link is asked for the password to open it.',
              style: hint,
            ),
          ),
        const SizedBox(height: Space.sm),
        if (_canName)
          Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(
                child: SettingsField(
                  controller: _name,
                  label: 'Custom name (optional)',
                  hint: 'q4-plan',
                ),
              ),
              const SizedBox(width: Space.sm),
              LabelButton(
                'Save name',
                onPressed: () {
                  final name = _name.text.trim();
                  _change(linkChange(setName: true, name: name.isEmpty ? null : name));
                },
              ),
            ],
          )
        else
          Text(
            'Add a password or make it invite-only to give it a custom name: a name alone '
            'can be guessed.',
            style: hint,
          ),
      ],
    );
  }
}

class _NewLink extends StatefulWidget {
  const _NewLink({required this.share});

  final ShareState share;

  @override
  State<_NewLink> createState() => _NewLinkState();
}

class _NewLinkState extends State<_NewLink> {
  var _open = false;
  var _level = 'read';
  var _scope = 'anyone';
  var _days = 0;
  final _password = TextEditingController();

  @override
  void dispose() {
    _password.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    final password = _password.text;
    final done = await widget.share.createLink(
      NewLink(
        level: _level,
        scope: _scope,
        password: password.isEmpty ? null : password,
        expiresAt: _expiryIn(_days),
      ),
    );
    if (done && mounted) {
      _password.clear();
      setState(() => _open = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    if (!_open) {
      return Align(
        alignment: Alignment.centerLeft,
        child: LabelButton('New link', onPressed: () => setState(() => _open = true)),
      );
    }
    return Container(
      padding: const EdgeInsets.all(Space.md),
      decoration: BoxDecoration(
        color: palette.sidebar,
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          LinkChoice<String>(
            label: 'Link level',
            values: linkLevels,
            chosen: _level,
            onChosen: (level) => setState(() => _level = level),
          ),
          if (_level == 'write')
            Padding(
              padding: const EdgeInsets.only(top: Space.xs),
              child: Text(
                'Anyone with this link can change the page. Consider setting its agent access '
                'to Comment only, so text from outside can’t instruct your agents.',
                style: TextStyle(fontSize: Font.small, height: 1.5, color: palette.muted),
              ),
            ),
          const SizedBox(height: Space.sm),
          LinkChoice<String>(
            label: 'Who the link opens for',
            values: _scopes,
            chosen: _scope,
            onChosen: (scope) => setState(() => _scope = scope),
          ),
          const SizedBox(height: Space.sm),
          LinkChoice<int>(
            label: 'Expires',
            values: _expiries,
            chosen: _days,
            onChosen: (days) => setState(() => _days = days),
          ),
          const SizedBox(height: Space.sm),
          SettingsField(controller: _password, obscure: true, label: 'Password (optional)'),
          const SizedBox(height: Space.md),
          Row(
            mainAxisAlignment: MainAxisAlignment.end,
            children: [
              LabelButton('Cancel', onPressed: () => setState(() => _open = false)),
              const SizedBox(width: Space.sm),
              ValueListenableBuilder<bool>(
                valueListenable: widget.share.busy,
                builder: (context, busy, _) => LabelButton(
                  'Make link',
                  tone: ButtonTone.primary,
                  busy: busy,
                  onPressed: _create,
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
