// The Share dialog (docs/06 §10): Invite only and Public link side by side. Invites pick a
// person from Share with (or the server's people), or take any email as a new guest, at Can view,
// comment or edit; everyone with access shows, with access through a page above named, and
// Remove takes one away with Undo. Links each have a level, an expiry, an optional password,
// and Copy or New code; Revoke asks first, as a revoked link can't be brought back. A link's
// address shows once, after it is made or given a new code, and is never logged.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart' show failureWords;
import '../../rust/api/sharing.dart';
import '../../state/notices.dart';
import '../../state/page_paths.dart';
import '../../state/share_state.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../layout.dart';
import '../kit/menu_button.dart';
import '../kit/notice_layer.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../settings/settings_parts.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'link_rows.dart';

// Only pages on the server can be shared.
bool canShare(String path) => sideOf(path) == 'server';

Future<void> showShareDialog(BuildContext context, Workspace workspace, String path) =>
    showPanel<void>(context, (context) => ShareDialog(workspace: workspace, path: path));

class ShareDialog extends StatefulWidget {
  const ShareDialog({super.key, required this.workspace, required this.path});

  final Workspace workspace;
  final String path;

  @override
  State<ShareDialog> createState() => _ShareDialogState();
}

class _ShareDialogState extends State<ShareDialog> {
  late final _share = ShareState(widget.workspace.backend, widget.path)..load();

  @override
  void dispose() {
    _share.dispose();
    super.dispose();
  }

  String get _title => widget.workspace.sidebar.titleOf(widget.path) ?? 'this page';

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): () => Navigator.of(context).pop(),
      },
      // The window's notices sit under a dialog's backdrop, so it shows them itself for the
      // Undo after removing someone.
      child: Stack(
        fit: StackFit.expand,
        children: [
          PanelCard(
            label: 'Share $_title',
            width: 600,
            child: FocusScope(
              autofocus: true,
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(Space.xl),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    PanelIntro(
                      'Share “$_title”',
                      words:
                          'People you invite and link holders see this page and the pages under it, '
                          'never the pages above.',
                      onClose: () => Navigator.of(context).pop(),
                    ),
                    ValueListenableBuilder<String?>(
                      valueListenable: _share.failure,
                      builder: (context, failure, _) =>
                          failure == null ? const SizedBox.shrink() : FailureLine(failure),
                    ),
                    ValueListenableBuilder<String?>(
                      valueListenable: _share.readFailure,
                      builder: (context, failure, _) => failure == null
                          ? _Body(
                              share: _share,
                              notices: widget.workspace.notices,
                              // Every member of a calendar edits, as in TimeTree.
                              level: widget.workspace.calendar.list.infoOf(widget.path) == null
                                  ? 'view'
                                  : 'edit',
                            )
                          : Padding(
                              padding: const EdgeInsets.only(top: Space.lg),
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Text(
                                    'Couldn’t read who has access. $failure',
                                    style: TextStyle(fontSize: Font.ui, color: palette.error),
                                  ),
                                  const SizedBox(height: Space.sm),
                                  LabelButton('Try again', onPressed: _share.load),
                                ],
                              ),
                            ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          NoticeLayer(
            notices: widget.workspace.notices,
            importing: widget.workspace.notionProgress,
          ),
        ],
      ),
    );
  }
}

class _Body extends StatelessWidget {
  const _Body({required this.share, required this.notices, required this.level});

  final ShareState share;
  final Notices notices;
  // The invite level the picker starts at.
  final String level;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      const SizedBox(height: Space.lg),
      const SectionTitle('Invite only'),
      _Invite(share: share, level: level),
      ValueListenableBuilder<SentInvite?>(
        valueListenable: share.invite,
        builder: (context, invite, _) => invite == null
            ? const SizedBox.shrink()
            : CopyBox(
                words: 'No email went out. Send them this invite link yourself:',
                value: invite.link,
                notices: notices,
              ),
      ),
      ValueListenableBuilder<PageAccess?>(
        valueListenable: share.access,
        builder: (context, access, _) => access == null
            ? const Padding(
                padding: EdgeInsets.only(top: Space.md),
                child: Skeleton(label: 'Reading who has access', rows: 2),
              )
            : _People(share: share, notices: notices, access: access),
      ),
      const SizedBox(height: Space.xl),
      const SectionTitle('Public link'),
      LinkSection(share: share, notices: notices),
    ],
  );
}

class SectionTitle extends StatelessWidget {
  const SectionTitle(this.words, {super.key});

  final String words;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: Semantics(
        header: true,
        child: Text(
          words,
          style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text),
        ),
      ),
    );
  }
}

// Something to copy (an invite link, a new link's address) with its Copy button.
class CopyBox extends StatelessWidget {
  const CopyBox({super.key, required this.words, required this.value, required this.notices});

  final String words;
  final String value;
  final Notices notices;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final tint = palette.tones.blue;
    return Container(
      margin: const EdgeInsets.only(top: Space.sm),
      padding: const EdgeInsets.all(Space.md),
      decoration: BoxDecoration(
        color: tint.fill,
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            words,
            style: TextStyle(fontSize: Font.small, color: tint.ink),
          ),
          const SizedBox(height: Space.xs),
          Row(
            children: [
              Expanded(
                child: SelectableText(
                  value,
                  maxLines: 1,
                  style: TextStyle(
                    fontSize: Font.ui,
                    fontFamily: Font.mono,
                    fontFamilyFallback: Font.monoFallback,
                    color: tint.ink,
                  ),
                ),
              ),
              const SizedBox(width: Space.sm),
              LabelButton(
                'Copy',
                tone: ButtonTone.primary,
                onPressed: () async {
                  await Clipboard.setData(ClipboardData(text: value));
                  notices.say('Copied.');
                },
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class _Invite extends StatefulWidget {
  const _Invite({required this.share, required this.level});

  final ShareState share;
  final String level;

  @override
  State<_Invite> createState() => _InviteState();
}

class _InviteState extends State<_Invite> {
  final _who = TextEditingController();
  late var _level = widget.level;
  PickPerson? _picked;
  // The suggestion the arrow keys are on: the matches in order, then the guest; -1 for none.
  var _active = -1;

  @override
  void initState() {
    super.initState();
    _who.addListener(() => setState(() => _active = -1));
  }

  @override
  void dispose() {
    _who.dispose();
    super.dispose();
  }

  List<PickPerson> _matches(List<PickPerson> people) {
    final typed = _who.text.trim().toLowerCase();
    if (typed.isEmpty || _picked != null) return const [];
    return [
      for (final person in people)
        if (person.name.toLowerCase().contains(typed) || person.email.toLowerCase().contains(typed))
          person,
    ].take(5).toList();
  }

  void _pick(PickPerson person) {
    _picked = person;
    _who.text = person.name.isEmpty ? person.email : person.name;
  }

  void _step(int by, int count) {
    if (count == 0) return;
    setState(() => _active = _active < 0 ? (by > 0 ? 0 : count - 1) : (_active + by) % count);
  }

  // Enter takes the person the arrows are on; otherwise it invites what is typed.
  void _submit(List<PickPerson> matches) {
    if (_active >= 0 && _active < matches.length) {
      _pick(matches[_active]);
    } else {
      _invite();
    }
  }

  Future<void> _invite() async {
    final typed = _who.text.trim();
    final picked = _picked;
    if (picked == null && !isEmail(typed)) {
      widget.share.failure.value = 'Pick someone from the list, or type their email address.';
      return;
    }
    final done = await widget.share.share(
      person: picked,
      email: picked == null ? typed : null,
      level: _level,
    );
    if (done && mounted) {
      _picked = null;
      _who.clear();
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final typed = _who.text.trim();
    return ValueListenableBuilder<List<PickPerson>>(
      valueListenable: widget.share.people,
      builder: (context, people, _) {
        final matches = _matches(people);
        final guest =
            _picked == null &&
            isEmail(typed) &&
            !people.any((person) => person.email.toLowerCase() == typed.toLowerCase());
        final count = matches.length + (guest ? 1 : 0);
        final field = CallbackShortcuts(
          bindings: {
            if (count > 0) ...{
              const SingleActivator(LogicalKeyboardKey.arrowDown): () => _step(1, count),
              const SingleActivator(LogicalKeyboardKey.arrowUp): () => _step(-1, count),
            },
          },
          child: SettingsField(
            controller: _who,
            label: 'Name or email',
            hint: 'grace@example.com',
            onSubmitted: (_) => _submit(matches),
          ),
        );
        final level = MenuButton(
          levelName(inviteLevels, _level),
          entries: [
            for (final (level, name) in inviteLevels)
              MenuEntry(name, () => setState(() => _level = level), checked: level == _level),
          ],
        );
        final invite = ValueListenableBuilder<bool>(
          valueListenable: widget.share.busy,
          builder: (context, busy, _) => LabelButton(
            'Invite',
            tone: ButtonTone.primary,
            busy: busy,
            onPressed: typed.isEmpty ? null : _invite,
          ),
        );
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            // A phone has no width for all three side by side.
            if (isPhone(context)) ...[
              field,
              const SizedBox(height: Space.sm),
              Row(children: [level, const Spacer(), invite]),
            ] else
              Row(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  Expanded(child: field),
                  const SizedBox(width: Space.sm),
                  level,
                  const SizedBox(width: Space.sm),
                  invite,
                ],
              ),
            if (count > 0)
              Semantics(
                container: true,
                explicitChildNodes: true,
                label: 'Suggestions',
                child: Container(
                  margin: const EdgeInsets.only(top: Space.xs),
                  padding: const EdgeInsets.all(Space.xs),
                  decoration: BoxDecoration(
                    color: palette.raised,
                    borderRadius: BorderRadius.circular(Space.radiusSm),
                    border: Border.all(color: palette.border),
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      for (final (at, person) in matches.indexed)
                        Pressable(
                          selected: at == _active,
                          onPressed: () => _pick(person),
                          child: _PersonLine(
                            name: person.name,
                            detail: person.peer
                                ? '${person.email}, already shared with'
                                : person.email,
                          ),
                        ),
                      if (guest)
                        Pressable(
                          selected: matches.length == _active,
                          onPressed: _invite,
                          child: _PersonLine(
                            name: 'Invite $typed',
                            detail: 'They get a guest account that sees only what you share.',
                          ),
                        ),
                    ],
                  ),
                ),
              ),
          ],
        );
      },
    );
  }
}

class _PersonLine extends StatelessWidget {
  const _PersonLine({required this.name, required this.detail, this.badge});

  final String name;
  final String detail;
  final String? badge;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Flexible(
              child: Text(
                name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
            ),
            if (badge != null) ...[
              const SizedBox(width: Space.tight),
              Text(
                badge!,
                style: TextStyle(fontSize: Font.small, color: palette.faint),
              ),
            ],
          ],
        ),
        Text(
          detail,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(fontSize: Font.small, color: palette.muted),
        ),
      ],
    );
  }
}

// A person's name, or their email while they have none.
String _nameOf(DirectAccess person) => person.name.isEmpty ? person.email : person.name;

class _People extends StatelessWidget {
  const _People({required this.share, required this.notices, required this.access});

  final ShareState share;
  final Notices notices;
  final PageAccess access;

  // Removes at once; Undo shares the page with them again at the level they had.
  Future<void> _remove(DirectAccess person) async {
    final name = _nameOf(person);
    if (!await share.unshare(person)) return;
    notices.say(
      'Removed $name from this page.',
      actionLabel: 'Undo',
      action: () async {
        try {
          await share.restore(person);
        } on Object catch (error) {
          notices.error('Couldn’t put $name back. ${failureWords(error)}');
        }
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    if (access.direct.isEmpty && access.inherited.isEmpty) {
      return Padding(
        padding: const EdgeInsets.only(top: Space.md),
        child: Text(
          'Only you can open this page.',
          style: TextStyle(fontSize: Font.ui, color: palette.muted),
        ),
      );
    }
    return Padding(
      padding: const EdgeInsets.only(top: Space.md),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final person in access.direct)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: Space.xs),
              child: Row(
                children: [
                  Expanded(
                    child: _PersonLine(
                      name: _nameOf(person),
                      detail: person.email,
                      badge: person.guest ? 'Guest' : null,
                    ),
                  ),
                  MenuButton(
                    levelName(inviteLevels, person.level),
                    entries: [
                      for (final (level, name) in inviteLevels)
                        MenuEntry(
                          name,
                          () => share.setLevel(person, level),
                          checked: level == person.level,
                        ),
                      null,
                      MenuEntry('Remove', () => _remove(person), destructive: true),
                    ],
                  ),
                ],
              ),
            ),
          for (final person in access.inherited)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: Space.xs),
              child: _PersonLine(
                name: person.name,
                detail: '${levelName(inviteLevels, person.level)} through “${person.viaTitle}”',
              ),
            ),
        ],
      ),
    );
  }
}

// The width a name takes on a computer, so the buttons beside them line up.
const _labelColumn = 150.0;

// Picks a link level, scope or the like from a menu, named on its left; a phone puts the name
// above it.
class LinkChoice<T> extends StatelessWidget {
  const LinkChoice({
    super.key,
    required this.label,
    required this.values,
    required this.chosen,
    required this.onChosen,
  });

  final String label;
  final List<(T, String)> values;
  final T chosen;
  final ValueChanged<T> onChosen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final name = values.firstWhere((each) => each.$1 == chosen).$2;
    // The name above is read out by the button, so it isn't a node of its own.
    final button = Semantics(
      label: label,
      child: MenuButton(
        name,
        entries: [
          for (final (value, words) in values)
            MenuEntry(words, () => onChosen(value), checked: value == chosen),
        ],
      ),
    );
    if (isPhone(context)) {
      return SettingsLabel(
        label,
        child: Align(alignment: Alignment.centerLeft, child: button),
      );
    }
    return Row(
      children: [
        SizedBox(
          width: _labelColumn,
          child: ExcludeSemantics(
            child: Text(
              label,
              style: TextStyle(fontSize: Font.ui, color: palette.muted),
            ),
          ),
        ),
        button,
      ],
    );
  }
}
