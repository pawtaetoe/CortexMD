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
            for (final (at, link) in list.links.indexed)
              _LinkRow(
                key: ValueKey(link.id),
                link: link,
                first: at == 0,
                share: share,
                notices: notices,
              ),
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

// A custom name needs a password or invited scope, as a name alone can be guessed.
bool _canName(PublicLink link) => link.password || link.scope == 'invited';

class _LinkRow extends StatefulWidget {
  const _LinkRow({
    super.key,
    required this.link,
    required this.first,
    required this.share,
    required this.notices,
  });

  final PublicLink link;
  // The top one has no line over it.
  final bool first;
  final ShareState share;
  final Notices notices;

  @override
  State<_LinkRow> createState() => _LinkRowState();
}

class _LinkRowState extends State<_LinkRow> {
  var _open = false;
  // A password or name is on its way; one at a time, so an older one can't land last.
  var _saving = false;
  // Held here, as Done saves what was typed in the settings below it.
  late final _name = TextEditingController(text: _link.name ?? '');
  final _password = TextEditingController();

  PublicLink get _link => widget.link;

  // A name field left as it was follows the link, so Done can't put an old name back.
  @override
  void didUpdateWidget(_LinkRow old) {
    super.didUpdateWidget(old);
    final before = old.link.name ?? '';
    final now = _link.name ?? '';
    if (now != before && _name.text == before) _name.text = now;
  }

  @override
  void dispose() {
    _name.dispose();
    _password.dispose();
    super.dispose();
  }

  // The password and name typed but not saved; null when there are none.
  LinkChange? get _typed {
    final password = _password.text;
    final name = _name.text.trim();
    final renamed = _canName(_link) && name != (_link.name ?? '');
    if (password.isEmpty && !renamed) return null;
    return linkChange(
      setPassword: password.isNotEmpty,
      password: password.isEmpty ? null : password,
      setName: renamed,
      name: !renamed || name.isEmpty ? null : name,
    );
  }

  // Saves a password or name; the password field empties only once the server took it.
  Future<bool> _save(LinkChange change) async {
    if (_saving) return false;
    setState(() => _saving = true);
    final saved = await widget.share.update(_link, change);
    if (!mounted) return false;
    setState(() => _saving = false);
    if (saved && _password.text == change.password) _password.clear();
    return saved;
  }

  // Saves what was typed, then closes; stays open when refused or more was typed meanwhile.
  Future<void> _done() async {
    final name = _name.text;
    final change = _typed;
    if (change != null && !await _save(change)) return;
    if (!mounted || (change != null && (_password.text.isNotEmpty || _name.text != name))) return;
    setState(() => _open = false);
  }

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
      padding: const EdgeInsets.symmetric(vertical: Space.sm),
      decoration: widget.first
          ? null
          : BoxDecoration(
              border: Border(top: BorderSide(color: palette.border)),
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
                  busy: _saving,
                  onPressed: _open ? _done : () => setState(() => _open = true),
                ),
              ],
            ],
          ),
          if (_open && via == null) ...[
            const SizedBox(height: Space.md),
            _LinkSettings(
              link: _link,
              share: widget.share,
              name: _name,
              password: _password,
              saving: _saving,
              onSave: _save,
            ),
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

class _LinkSettings extends StatelessWidget {
  const _LinkSettings({
    required this.link,
    required this.share,
    required this.name,
    required this.password,
    required this.saving,
    required this.onSave,
  });

  final PublicLink link;
  final ShareState share;
  // Owned by the link's row.
  final TextEditingController name;
  final TextEditingController password;
  // A password or name is on its way.
  final bool saving;
  final ValueChanged<LinkChange> onSave;

  void _change(LinkChange change) => share.update(link, change);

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
          chosen: link.level,
          onChosen: (level) => _change(linkChange(level: level)),
        ),
        const SizedBox(height: Space.sm),
        LinkChoice<String>(
          label: 'Who the link opens for',
          values: _scopes,
          chosen: link.scope,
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
              link.expiresAt == null ? 'Never' : 'Change',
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
        if (!link.password && link.scope != 'invited')
          AppCheckboxRow(
            value: link.showPreview,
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
                controller: password,
                obscure: true,
                label: link.password ? 'New password' : 'Password (optional)',
              ),
            ),
            const SizedBox(width: Space.sm),
            LabelButton(
              'Set',
              busy: saving,
              onPressed: () {
                final words = password.text;
                if (words.isNotEmpty) onSave(linkChange(setPassword: true, password: words));
              },
            ),
            if (link.password) ...[
              const SizedBox(width: Space.xs),
              LabelButton(
                'Remove',
                busy: saving,
                onPressed: () => onSave(linkChange(setPassword: true)),
              ),
            ],
          ],
        ),
        if (link.password)
          Padding(
            padding: const EdgeInsets.only(top: Space.xs),
            child: Text(
              'Anyone who has the link is asked for the password to open it.',
              style: hint,
            ),
          ),
        const SizedBox(height: Space.sm),
        if (_canName(link))
          Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(
                child: SettingsField(
                  controller: name,
                  saved: link.name,
                  label: 'Custom name (optional)',
                  hint: 'q4-plan',
                ),
              ),
              const SizedBox(width: Space.sm),
              LabelButton(
                'Save name',
                busy: saving,
                onPressed: () {
                  final words = name.text.trim();
                  onSave(linkChange(setName: true, name: words.isEmpty ? null : words));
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
