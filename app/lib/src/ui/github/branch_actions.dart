// Branch writes (Phase D): New branch, and Delete branch, which asks first and then offers
// Restore for ten seconds, recreating the branch at the sha it had. Live, so offline they say
// so; the default and protected branches are never offered Delete.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github_live.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../confirm.dart';
import '../kit/menu_button.dart';
import '../kit/popup.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';
import 'lock_parts.dart';
import 'lock_scope.dart';

// How long Restore stays on offer.
const restoreFor = Duration(seconds: 10);

// Whether a branch may be deleted: never the default or a protected one.
bool canDeleteBranch(BranchInfo branch) => !branch.isDefault && !branch.protected;

// A branch picked from a menu, its name above it.
class BranchPicker extends StatelessWidget {
  const BranchPicker({
    super.key,
    required this.label,
    required this.chosen,
    required this.branches,
    required this.onChosen,
  });

  final String label;
  final String? chosen;
  final List<String> branches;
  final ValueChanged<String> onChosen;

  @override
  Widget build(BuildContext context) => SettingsLabel(
    label,
    child: Align(
      alignment: Alignment.centerLeft,
      child: MenuButton(
        chosen ?? 'Choose a branch',
        name: label,
        enabled: branches.isNotEmpty,
        entries: [
          for (final each in branches)
            MenuEntry(each, () => onChosen(each), checked: each == chosen),
        ],
      ),
    ),
  );
}

// Asks for a name and where to start from. `onMade` hears of the branch once it is made, even
// when the dialog was closed meanwhile.
Future<void> showNewBranch(
  BuildContext context,
  Workspace workspace, {
  required String repo,
  required List<String> branches,
  required String start,
  required VoidCallback onMade,
}) => showPanel<void>(
  context,
  (context) => _NewBranchPanel(
    workspace: workspace,
    repo: repo,
    branches: branches,
    start: start,
    onMade: onMade,
  ),
);

class _NewBranchPanel extends StatefulWidget {
  const _NewBranchPanel({
    required this.workspace,
    required this.repo,
    required this.branches,
    required this.start,
    required this.onMade,
  });

  final Workspace workspace;
  final String repo;
  final List<String> branches;
  final String start;
  final VoidCallback onMade;

  @override
  State<_NewBranchPanel> createState() => _NewBranchPanelState();
}

class _NewBranchPanelState extends State<_NewBranchPanel> with RunsBusy<_NewBranchPanel> {
  final _name = TextEditingController();
  late var _from = widget.start;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    final name = _name.text.trim();
    if (!widget.workspace.repoLocks.editable(widget.repo)) return;
    if (name.isEmpty) {
      setState(() => failure = 'Give the branch a name.');
      return;
    }
    final (workspace, from) = (widget.workspace, _from);
    await runInPanel(
      workspace.notices,
      () async {
        await workspace.backend.github.createBranch(widget.repo, name, from);
        workspace.notices.say('Created $name from $from.');
        widget.onMade();
      },
      doing: 'create the branch $name',
      bare: true,
    );
  }

  @override
  Widget build(BuildContext context) => PanelCard(
    label: 'New branch',
    width: 440,
    child: Padding(
      padding: const EdgeInsets.all(Space.xl),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          PanelHeading('New branch', onClose: () => Navigator.of(context).pop()),
          const SizedBox(height: Space.md),
          SettingsField(
            controller: _name,
            label: 'Name',
            hint: 'feature/my-change',
            autofocus: true,
            onSubmitted: (_) => _create(),
          ),
          const SizedBox(height: Space.md),
          BranchPicker(
            label: 'From',
            chosen: _from,
            branches: widget.branches,
            onChosen: (branch) => setState(() => _from = branch),
          ),
          if (failure != null) FailureLine(failure!),
          ReadOnlyNote(workspace: widget.workspace, repo: widget.repo),
          const SizedBox(height: Space.xl),
          PanelFooter.custom(
            primary: LockedButton(
              'Create branch',
              workspace: widget.workspace,
              repo: widget.repo,
              tone: ButtonTone.primary,
              busy: busy,
              onPressed: _create,
            ),
          ),
        ],
      ),
    ),
  );
}

// Asks, deletes `name`, then offers Restore. True once it is deleted. `onChanged` hears whether
// the branch is gone, after the delete (true) and after a restore (false).
Future<bool> deleteBranchWithRestore(
  BuildContext context,
  Workspace workspace, {
  required String repo,
  required String name,
  required ValueChanged<bool> onChanged,
}) async {
  final sure = await confirm(
    context,
    title: 'Delete $name?',
    body: 'It is removed from $repo. You can restore it for a few seconds afterwards.',
    action: 'Delete branch',
  );
  if (!sure) return false;
  try {
    final sha = await workspace.backend.github.deleteBranch(repo, name);
    onChanged(true);
    offerRestore(workspace, repo: repo, name: name, sha: sha, onChanged: onChanged);
    return true;
  } on Object catch (error) {
    workspace.notices.error(failureWords(error));
    return false;
  }
}

// Says `name` was deleted, with Restore for a while: it makes the branch again at `sha`.
void offerRestore(
  Workspace workspace, {
  required String repo,
  required String name,
  required String sha,
  required ValueChanged<bool> onChanged,
}) => workspace.notices.say(
  'Deleted $name.',
  actionLabel: 'Restore',
  stay: restoreFor,
  action: () async {
    try {
      await workspace.backend.github.createBranch(repo, name, sha);
      workspace.notices.say('Restored $name.');
      onChanged(false);
    } on Object catch (error) {
      workspace.notices.error(failureWords(error));
    }
  },
);
