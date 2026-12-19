part of 'space_dialogs.dart';

const _roles = [('editor', 'Editor'), ('viewer', 'Viewer')];

String roleName(String role) => switch (role) {
  'owner' => 'Owner',
  'editor' => 'Editor',
  'viewer' => 'Viewer',
  _ => role,
};

Future<void> showMembers(BuildContext context, Workspace workspace, SpaceInfo space) =>
    showPanel<void>(context, (context) => _Members(workspace: workspace, space: space));

class _Members extends StatefulWidget {
  const _Members({required this.workspace, required this.space});

  final Workspace workspace;
  final SpaceInfo space;

  @override
  State<_Members> createState() => _MembersState();
}

class _MembersState extends State<_Members> with RunsBusy<_Members> {
  late Future<List<SpaceMember>> _members = _read();
  late var _people = _readPeople();
  // Why the people on the server couldn't be read; Add then asks for an email and reads again.
  Object? _peopleError;
  final _who = TextEditingController();
  var _role = 'editor';
  SentInvite? _invite;

  bool get _owner => widget.space.role == 'owner';

  Future<List<SpaceMember>> _read() => widget.workspace.backend.spaceMembers(widget.space.slug);

  Future<List<PickPerson>> _readPeople() => widget.workspace.backend.peopleToPick().then(
    (people) {
      _peopleError = null;
      return people;
    },
    onError: (Object error) {
      _peopleError = error;
      return const <PickPerson>[];
    },
  );

  @override
  void dispose() {
    _who.dispose();
    super.dispose();
  }

  Future<void> _run(String doing, Future<void> Function() change) async {
    await runBusy(() async {
      await change();
      if (!mounted) return;
      setState(() {
        _members = _read();
      });
    }, doing: doing);
  }

  Future<void> _add() async {
    final typed = _who.text.trim();
    if (_peopleError != null) _people = _readPeople();
    final people = await _people;
    if (!mounted) return;
    final known = people
        .where(
          (person) =>
              person.user != null &&
              (person.email.toLowerCase() == typed.toLowerCase() ||
                  person.name.toLowerCase() == typed.toLowerCase()),
        )
        .firstOrNull;
    if (known == null && !isEmail(typed)) {
      final error = _peopleError;
      setState(
        () => failure = error == null
            ? 'Type the name of someone on the server, or an email address.'
            : 'Couldn’t look up people on the server. ${failureWords(error)} '
                  'Type their email address instead.',
      );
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
            PanelIntro(
              'Members of ${space.name}',
              words: 'Editors change pages; viewers read them. Everyone sees the whole space.',
              onClose: () => Navigator.of(context).pop(),
            ),
            if (failure != null) FailureLine(failure!),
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
                  MenuButton(
                    roleName(_role),
                    name: 'Role',
                    entries: [
                      for (final (role, name) in _roles)
                        MenuEntry(name, () => setState(() => _role = role), checked: role == _role),
                    ],
                  ),
                  const SizedBox(width: Space.sm),
                  LabelButton('Add', tone: ButtonTone.primary, busy: busy, onPressed: _add),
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
                  return Row(
                    children: [
                      Expanded(
                        child: FailureLine(
                          'Couldn’t list the members. ${failureWords(snapshot.error!)}',
                        ),
                      ),
                      LabelButton(
                        'Try again',
                        onPressed: () => setState(() {
                          _members = _read();
                        }),
                      ),
                    ],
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
      padding: const EdgeInsets.symmetric(vertical: Space.xs),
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
            MenuButton(
              roleName(member.role),
              name: '$name’s role',
              entries: [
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
                    await _run('remove $name', () => backend.removeSpaceMember(slug, member.user));
                  }
                }, destructive: true),
              ],
            ),
        ],
      ),
    );
  }
}
