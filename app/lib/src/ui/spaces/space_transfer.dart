part of 'space_dialogs.dart';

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
