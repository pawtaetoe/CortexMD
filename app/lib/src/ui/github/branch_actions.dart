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

// Asks for a name and where to start from; the branch made, or null when cancelled.
Future<BranchInfo?> showNewBranch(
  BuildContext context,
  Workspace workspace, {
  required String repo,
  required List<String> branches,
  required String start,
}) => showPanel<BranchInfo>(
  context,
  (context) => _NewBranchPanel(workspace: workspace, repo: repo, branches: branches, start: start),
);

class _NewBranchPanel extends StatefulWidget {
  const _NewBranchPanel({
    required this.workspace,
    required this.repo,
    required this.branches,
    required this.start,
  });

  final Workspace workspace;
  final String repo;
  final List<String> branches;
  final String start;

  @override
  State<_NewBranchPanel> createState() => _NewBranchPanelState();
}

class _NewBranchPanelState extends State<_NewBranchPanel> {
  final _name = TextEditingController();
  late var _from = widget.start;
  String? _failure;
  var _busy = false;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    final name = _name.text.trim();
    if (!widget.workspace.repoLocks.editable(widget.repo)) return;
    if (name.isEmpty) {
      setState(() => _failure = 'Give the branch a name.');
      return;
    }
    setState(() {
      _busy = true;
      _failure = null;
    });
    try {
      final made = await widget.workspace.backend.github.createBranch(widget.repo, name, _from);
      widget.workspace.notices.say('Created $name from $_from.');
      if (mounted) Navigator.of(context).pop(made);
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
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
          if (_failure != null) FailureLine(_failure!),
          ReadOnlyNote(workspace: widget.workspace, repo: widget.repo),
          const SizedBox(height: Space.xl),
          Row(
            mainAxisAlignment: MainAxisAlignment.end,
            children: [
              LabelButton('Cancel', onPressed: () => Navigator.of(context).pop()),
              const SizedBox(width: Space.sm),
              LockedButton(
                'Create branch',
                workspace: widget.workspace,
                repo: widget.repo,
                tone: ButtonTone.primary,
                busy: _busy,
                onPressed: _create,
              ),
            ],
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
