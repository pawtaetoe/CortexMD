part of 'space_dialogs.dart';

const _roles = [('editor', 'Can edit'), ('viewer', 'Can view')];

String roleName(String role) => switch (role) {
  'owner' => 'Owner',
  'editor' => 'Can edit',
  'viewer' => 'Can view',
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
  final _people = ValueNotifier<List<PickPerson>>(const []);
  // Why the people on the server couldn't be read; Add then asks for an email and reads again.
  Object? _peopleError;
  var _role = 'editor';
  SentInvite? _invite;

  bool get _owner => widget.space.role == 'owner';

  Future<List<SpaceMember>> _read() => widget.workspace.backend.spaceMembers(widget.space.slug);

  @override
  void initState() {
    super.initState();
    if (_owner) _readPeople();
  }

  Future<void> _readPeople() async {
    try {
      final people = await widget.workspace.backend.peopleToPick();
      _peopleError = null;
      if (mounted) _people.value = people;
    } on Object catch (error) {
      _peopleError = error;
    }
  }

  @override
  void dispose() {
    _people.dispose();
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

  Future<bool> _add(PickPerson? person, String typed) async {
    if (person == null && !isEmail(typed)) {
      if (_peopleError != null) await _readPeople();
      if (!mounted) return false;
      final error = _peopleError;
      setState(
        () => failure = error == null
            ? pickSomeone
            : 'Couldn’t look up people on the server. ${failureWords(error)} '
                  'Type their email address instead.',
      );
      return false;
    }
    var done = false;
    await _run('add $typed', () async {
      final user = person?.user;
      final added = await widget.workspace.backend.addSpaceMember(
        widget.space.slug,
        user: user,
        email: user == null ? person?.email ?? typed : null,
        name: person?.name,
        role: _role,
      );
      final sent = added.invite;
      _invite = sent != null && !sent.emailed ? sent : null;
      done = true;
    });
    return done;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final space = widget.space;
    return PanelCard(
      label: 'Members of ${space.name}',
      width: 520,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelIntro(
              'Members of ${space.name}',
              words:
                  'Everyone here sees the whole space. Only its owner and people who can edit '
                  'change its pages.${_owner ? '' : ' $leaveSpaceHint'}',
            ),
            if (failure != null) FailureLine(failure!),
            if (_owner) ...[
              const SizedBox(height: Space.lg),
              InviteField(
                people: _people,
                action: 'Add',
                busy: busy,
                guestDetail: 'With no account on the server yet, they get a guest account.',
                onInvite: _add,
                level: MenuButton(
                  roleName(_role),
                  name: 'Role',
                  entries: [
                    for (final (role, name) in _roles)
                      MenuEntry(name, () => setState(() => _role = role), checked: role == _role),
                  ],
                ),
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
                if (firstRead(snapshot)) {
                  return const Skeleton(label: 'Reading members', rows: 3);
                }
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
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final member in snapshot.data!) _member(context, palette, member),
                  ],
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
      child: PersonRow(
        person: Column(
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
        level: !_owner || member.role == 'owner'
            ? Text(
                roleName(member.role),
                style: TextStyle(fontSize: Font.ui, color: palette.muted),
              )
            : MenuButton(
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
                      await _run(
                        'remove $name',
                        () => backend.removeSpaceMember(slug, member.user),
                      );
                    }
                  }, destructive: true),
                ],
              ),
      ),
    );
  }
}
