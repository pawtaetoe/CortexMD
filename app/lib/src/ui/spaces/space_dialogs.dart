// Spaces (docs/03 §4; docs/06 §2, §6): New space…, Make into a space… with its progress, the
// space's ⋯ menu, and its Members: roles, invites by name or email (a new email makes a guest)
// and removal.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/sharing.dart';
import '../../rust/api/spaces.dart';
import '../../state/share_state.dart';
import '../../state/space_actions.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../confirm.dart';
import '../popup.dart';
import '../pressable.dart';
import '../settings/settings_parts.dart';
import '../share/share_dialog.dart';
import '../tokens.dart';

const _roles = [('editor', 'Editor'), ('viewer', 'Viewer')];

String roleName(String role) => switch (role) {
  'owner' => 'Owner',
  'editor' => 'Editor',
  'viewer' => 'Viewer',
  _ => role,
};

Future<void> showNewSpace(BuildContext context, Workspace workspace) => showPanel<void>(
  context,
  (context) => _NameSpace(
    title: 'New space',
    words: 'A space holds pages you work on with others. You can invite members next.',
    action: 'Make space',
    onName: (name) async => await workspace.createSpace(name) != null,
  ),
);

Future<void> showMakeSpace(BuildContext context, Workspace workspace, String path) {
  final title = workspace.sidebar.titleOf(path) ?? 'this page';
  return showPanel<void>(
    context,
    (context) => _NameSpace(
      title: 'Make “$title” into a space',
      words: 'The page and its sub-pages move into a new space you own. Invite members next.',
      action: 'Make space',
      initial: title,
      progress: workspace.spaceProgress,
      onName: (name) => workspace.makeSpace(path, name),
    ),
  );
}

class _NameSpace extends StatefulWidget {
  const _NameSpace({
    required this.title,
    required this.words,
    required this.action,
    required this.onName,
    this.initial = '',
    this.progress,
  });

  final String title;
  final String words;
  final String action;
  final String initial;
  final ValueNotifier<(int, int)?>? progress;
  // Whether it worked; a failure is said by the workspace.
  final Future<bool> Function(String name) onName;

  @override
  State<_NameSpace> createState() => _NameSpaceState();
}

class _NameSpaceState extends State<_NameSpace> {
  late final _name = TextEditingController(text: widget.initial);
  var _busy = false;
  String? _invalid;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _go() async {
    final name = _name.text.trim();
    if (name.isEmpty) {
      setState(() => _invalid = 'Give the space a name.');
      return;
    }
    setState(() {
      _busy = true;
      _invalid = null;
    });
    final done = await widget.onName(name);
    if (!mounted) return;
    if (done) {
      Navigator.of(context).pop();
    } else {
      setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final progress = widget.progress;
    return PanelCard(
      label: widget.title,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading(widget.title, onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.xs),
            Text(
              widget.words,
              style: TextStyle(fontSize: Font.small, height: 1.5, color: palette.muted),
            ),
            const SizedBox(height: Space.lg),
            SettingsField(
              controller: _name,
              label: 'Name',
              autofocus: true,
              onSubmitted: (_) => _go(),
            ),
            if (_invalid != null) FailureLine(_invalid!),
            if (progress != null && _busy)
              ValueListenableBuilder<(int, int)?>(
                valueListenable: progress,
                builder: (context, copied, _) {
                  final (done, total) = copied ?? (0, 0);
                  return Padding(
                    padding: const EdgeInsets.only(top: Space.md),
                    child: Semantics(
                      liveRegion: true,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          LinearProgressIndicator(
                            value: total == 0 ? null : done / total,
                            color: palette.accentFill,
                            backgroundColor: palette.codeFill,
                          ),
                          const SizedBox(height: Space.xs),
                          Text(
                            total == 0
                                ? 'Getting the pages ready…'
                                : 'Copied $done of $total pages…',
                            style: TextStyle(fontSize: Font.small, color: palette.muted),
                          ),
                        ],
                      ),
                    ),
                  );
                },
              ),
            const SizedBox(height: Space.xl),
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                LabelButton('Cancel', onPressed: _busy ? null : () => Navigator.of(context).pop()),
                const SizedBox(width: Space.sm),
                LabelButton(widget.action, tone: ButtonTone.primary, busy: _busy, onPressed: _go),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

// A space's ⋯ menu (React's SpaceMenu): Members… and Recent changes for everyone; its owner
// renames it, sets what agents may do, hands it on, moves it back to personal or deletes it.
// An archived space can only be deleted, by its owner; others are told why they can't change
// it.
List<MenuItem?> spaceMenu(BuildContext context, Workspace workspace, SpaceInfo space) {
  final owner = space.role == 'owner';
  final live = !space.archived;
  final groups = <List<MenuItem>>[
    [
      MenuEntry('Members…', () => showMembers(context, workspace, space)),
      MenuEntry('Recent changes', () => workspace.openChanges(space)),
    ],
    if (owner && live) ...[
      [MenuEntry('Rename…', () => showRenameSpace(context, workspace, space))],
      [
        for (final (agents, label) in agentAccessChoices)
          MenuEntry(
            label,
            () => workspace.setSpaceAgents(space, agents),
            checked: space.agents == agents,
          ),
      ],
      [
        MenuEntry('Transfer ownership…', () => showTransferSpace(context, workspace, space)),
        MenuEntry('Move back to personal…', () async {
          final sure = await confirm(
            context,
            title: 'Move ${space.name} back to personal?',
            body:
                'Its pages are copied under a new page on your Server, and the space is '
                'archived for everyone in it.',
            action: 'Move back',
          );
          if (sure) await workspace.spaceToPersonal(space);
        }),
      ],
    ],
    if (owner)
      [
        MenuEntry('Delete space…', () async {
          final others = space.members - 1;
          final sure = await confirmTyped(
            context,
            title: 'Delete ${space.name}?',
            body:
                '${others > 0 ? 'It goes for all ${space.members} members, you included,' : 'It goes for you, its only member,'} '
                'with every page in it. The server keeps a copy for 30 days, which its admin '
                'can restore.',
            action: 'Delete space',
            name: space.name,
          );
          if (sure) await workspace.deleteSpace(space);
        }, destructive: true),
      ]
    else
      [
        MenuNote(
          lines: [
            space.archived ? 'This space is archived.' : 'Only its owner can change this space.',
          ],
        ),
      ],
  ];
  return [
    for (final (at, group) in groups.indexed) ...[if (at > 0) null, ...group],
  ];
}

// Rename…: every member sees the new name; its slug, and so its links, stay.
Future<void> showRenameSpace(BuildContext context, Workspace workspace, SpaceInfo space) =>
    showPanel<void>(
      context,
      (context) => _NameSpace(
        title: 'Rename ${space.name}',
        words:
            'Every member sees the new name. Links and agents keep reaching it as '
            '@${space.slug}.',
        action: 'Rename',
        initial: space.name,
        onName: (name) async => name == space.name || await workspace.renameSpace(space, name),
      ),
    );

// Transfer ownership…: another full member becomes its owner; the owner stays an editor.
Future<void> showTransferSpace(BuildContext context, Workspace workspace, SpaceInfo space) =>
    showPanel<void>(context, (context) => _Transfer(workspace: workspace, space: space));

class _Transfer extends StatefulWidget {
  const _Transfer({required this.workspace, required this.space});

  final Workspace workspace;
  final SpaceInfo space;

  @override
  State<_Transfer> createState() => _TransferState();
}

class _TransferState extends State<_Transfer> {
  late Future<List<SpaceMember>> _members = _read();
  SpaceMember? _picked;
  var _busy = false;

  Future<List<SpaceMember>> _read() => widget.workspace.backend.spaceMembers(widget.space.slug);

  Future<void> _transfer() async {
    final picked = _picked;
    if (picked == null) return;
    setState(() => _busy = true);
    final done = await widget.workspace.transferSpace(widget.space, picked);
    if (!mounted) return;
    if (done) {
      Navigator.of(context).pop();
    } else {
      setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final space = widget.space;
    return PanelCard(
      label: 'Transfer ${space.name}',
      scrolls: false,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('Transfer ${space.name}', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.xs),
            Text(
              'The member you choose becomes its owner, who manages its members and settings. '
              'You stay on as an editor.',
              style: TextStyle(fontSize: Font.small, height: 1.5, color: palette.muted),
            ),
            const SizedBox(height: Space.lg),
            Flexible(
              child: FutureBuilder<List<SpaceMember>>(
                future: _members,
                builder: (context, snapshot) {
                  if (snapshot.hasError) {
                    return Row(
                      children: [
                        Expanded(
                          child: FailureLine(
                            'Couldn’t read its members. ${failureWords(snapshot.error!)}',
                          ),
                        ),
                        LabelButton(
                          'Try again',
                          onPressed: () => setState(() => _members = _read()),
                        ),
                      ],
                    );
                  }
                  final members = snapshot.data;
                  // Room for two rows while they load, so the panel doesn't jump.
                  if (members == null) return const SizedBox(height: 2 * 44);
                  // Guests can't own a space, as they can't make one (docs/06 §3).
                  final candidates = [
                    for (final member in members)
                      if (member.role != 'owner' && !member.guest) member,
                  ];
                  if (candidates.isEmpty) {
                    return Text(
                      'There’s nobody to hand it to yet. Add a member who isn’t a guest first.',
                      style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
                    );
                  }
                  return ListView(
                    shrinkWrap: true,
                    children: [
                      for (final member in candidates)
                        Pressable(
                          onPressed: _busy ? null : () => setState(() => _picked = member),
                          selected: _picked?.user == member.user,
                          label: member.name,
                          padding: const EdgeInsets.all(Space.sm),
                          child: ExcludeSemantics(
                            child: Row(
                              children: [
                                Icon(
                                  _picked?.user == member.user
                                      ? Icons.radio_button_checked
                                      : Icons.radio_button_unchecked,
                                  size: 16,
                                  color: palette.accent,
                                ),
                                const SizedBox(width: Space.sm),
                                Expanded(
                                  child: Column(
                                    crossAxisAlignment: CrossAxisAlignment.start,
                                    children: [
                                      Text(
                                        member.name,
                                        style: TextStyle(fontSize: Font.ui, color: palette.text),
                                      ),
                                      Text(
                                        member.email,
                                        style: TextStyle(
                                          fontSize: Font.small,
                                          color: palette.muted,
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),
                    ],
                  );
                },
              ),
            ),
            const SizedBox(height: Space.xl),
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                LabelButton('Cancel', onPressed: _busy ? null : () => Navigator.of(context).pop()),
                const SizedBox(width: Space.sm),
                LabelButton(
                  'Transfer',
                  tone: ButtonTone.primary,
                  busy: _busy,
                  onPressed: _picked == null ? null : _transfer,
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

Future<void> showMembers(BuildContext context, Workspace workspace, SpaceInfo space) =>
    showPanel<void>(context, (context) => _Members(workspace: workspace, space: space));

class _Members extends StatefulWidget {
  const _Members({required this.workspace, required this.space});

  final Workspace workspace;
  final SpaceInfo space;

  @override
  State<_Members> createState() => _MembersState();
}

class _MembersState extends State<_Members> {
  late Future<List<SpaceMember>> _members = _read();
  late final Future<List<PickPerson>> _people = widget.workspace.backend.peopleToPick().catchError(
    (Object _) => const <PickPerson>[],
  );
  final _who = TextEditingController();
  var _role = 'editor';
  var _busy = false;
  String? _failure;
  SentInvite? _invite;

  bool get _owner => widget.space.role == 'owner';

  Future<List<SpaceMember>> _read() => widget.workspace.backend.spaceMembers(widget.space.slug);

  @override
  void dispose() {
    _who.dispose();
    super.dispose();
  }

  Future<void> _run(String doing, Future<void> Function() change) async {
    setState(() {
      _busy = true;
      _failure = null;
    });
    try {
      await change();
      if (mounted) setState(() => _members = _read());
    } on Object catch (error) {
      if (mounted) setState(() => _failure = 'Couldn’t $doing. ${failureWords(error)}');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _add() async {
    final typed = _who.text.trim();
    final people = await _people;
    final known = people
        .where(
          (person) =>
              person.user != null &&
              (person.email.toLowerCase() == typed.toLowerCase() ||
                  person.name.toLowerCase() == typed.toLowerCase()),
        )
        .firstOrNull;
    if (known == null && !isEmail(typed)) {
      setState(() => _failure = 'Type the name of someone on the server, or an email address.');
      return;
    }
    await _run('add $typed', () async {
      final added = await widget.workspace.backend.addSpaceMember(
        widget.space.slug,
        user: known?.user,
        email: known == null ? typed : null,
        role: _role,
      );
      final sent = added.invite;
      _invite = sent != null && !sent.emailed ? sent : null;
      _who.clear();
    });
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final space = widget.space;
    return PanelCard(
      label: 'Members of ${space.name}',
      width: 520,
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('Members of ${space.name}', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.xs),
            Text(
              'Editors change pages; viewers read them. Everyone sees the whole space.',
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
            if (_failure != null) FailureLine(_failure!),
            if (_owner) ...[
              const SizedBox(height: Space.lg),
              Row(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  Expanded(
                    child: SettingsField(
                      controller: _who,
                      label: 'Name or email',
                      onSubmitted: (_) => _add(),
                    ),
                  ),
                  const SizedBox(width: Space.sm),
                  Builder(
                    builder: (button) => LabelButton(
                      '${roleName(_role)} ▾',
                      onPressed: () => showMenuFrom(button, [
                        for (final (role, name) in _roles)
                          MenuEntry(
                            name,
                            () => setState(() => _role = role),
                            checked: role == _role,
                          ),
                      ]),
                    ),
                  ),
                  const SizedBox(width: Space.sm),
                  LabelButton('Add', tone: ButtonTone.primary, busy: _busy, onPressed: _add),
                ],
              ),
              if (_invite != null)
                CopyBox(
                  words: 'No email went out. Send them this invite link yourself:',
                  value: _invite!.link,
                  notices: widget.workspace.notices,
                ),
            ],
            const SizedBox(height: Space.lg),
            FutureBuilder<List<SpaceMember>>(
              future: _members,
              builder: (context, snapshot) {
                if (snapshot.hasError) {
                  return Text(
                    'Couldn’t list the members. ${failureWords(snapshot.error!)}',
                    style: TextStyle(fontSize: Font.ui, color: palette.error),
                  );
                }
                final members = snapshot.data;
                if (members == null) return const SizedBox(height: 48);
                return Column(
                  children: [for (final member in members) _member(context, palette, member)],
                );
              },
            ),
          ],
        ),
      ),
    );
  }

  Widget _member(BuildContext context, Palette palette, SpaceMember member) {
    final slug = widget.space.slug;
    final backend = widget.workspace.backend;
    final name = member.name.isEmpty ? member.email : member.name;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Row(
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  member.guest ? '$name (guest)' : name,
                  style: TextStyle(fontSize: Font.ui, color: palette.text),
                ),
                Text(
                  member.email,
                  style: TextStyle(fontSize: Font.small, color: palette.muted),
                ),
              ],
            ),
          ),
          if (!_owner || member.role == 'owner')
            Text(
              roleName(member.role),
              style: TextStyle(fontSize: Font.ui, color: palette.muted),
            )
          else
            Builder(
              builder: (button) => LabelButton(
                '${roleName(member.role)} ▾',
                onPressed: () => showMenuFrom(button, [
                  for (final (role, label) in _roles)
                    MenuEntry(
                      label,
                      () => _run(
                        'change $name’s role',
                        () => backend.setSpaceRole(slug, member.user, role),
                      ),
                      checked: role == member.role,
                    ),
                  null,
                  MenuEntry('Remove', () async {
                    final sure = await confirm(
                      context,
                      title: 'Remove $name from ${widget.space.name}?',
                      body: 'They lose access, and the space leaves their devices.',
                      action: 'Remove',
                    );
                    if (sure) {
                      await _run(
                        'remove $name',
                        () => backend.removeSpaceMember(slug, member.user),
                      );
                    }
                  }, destructive: true),
                ]),
              ),
            ),
        ],
      ),
    );
  }
}
