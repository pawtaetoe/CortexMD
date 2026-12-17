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
import '../kit/app_progress.dart';
import '../kit/buttons.dart';
import '../confirm.dart';
import '../github/link_repos.dart';
import '../kit/menu_button.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../settings/settings_parts.dart';
import '../share/share_dialog.dart';
import '../kit/tokens.dart';

part 'space_members.dart';
part 'space_transfer.dart';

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
                          AppProgress.bar(
                            value: total == 0 ? null : done / total,
                            color: palette.accentFill,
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
// renames it, links repositories, sets what agents may do, hands it on, moves it back to
// personal or deletes it.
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
      linkMenuEntries(context, workspace, 'space:${space.slug}'),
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
        words: 'Every member sees the new name. Links to it keep working.',
        action: 'Rename',
        initial: space.name,
        onName: (name) async => name == space.name || await workspace.renameSpace(space, name),
      ),
    );
