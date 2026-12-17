// Who and what reaches the repository (docs/04 §5): collaborators and their invitations,
// rulesets with their rules and the Protect default branch template, and deploy keys.
import 'package:flutter/material.dart';

import '../../rust/api/github_admin.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../confirm.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';
import 'admin_details.dart';
import 'admin_view.dart';
import 'lock_parts.dart';
import 'lock_scope.dart';

const _roles = ['read', 'triage', 'write', 'maintain', 'admin'];

String _roleName(String role) => '${role[0].toUpperCase()}${role.substring(1)}';

// What a ruleset applies to, as GitHub names it, in the plural.
const _targetNames = {'branch': 'branches', 'tag': 'tags', 'push': 'pushes'};

// A role, changed from a menu.
class _RoleButton extends StatelessWidget {
  const _RoleButton({
    required this.workspace,
    required this.repo,
    required this.role,
    required this.onChosen,
  });

  final Workspace workspace;
  final String repo;
  final String role;
  final ValueChanged<String> onChosen;

  @override
  Widget build(BuildContext context) => LockedMenuButton(
    _roleName(role),
    workspace: workspace,
    repo: repo,
    name: 'Role',
    entries: [
      for (final each in _roles)
        MenuEntry(_roleName(each), () => onChosen(each), checked: each == role),
    ],
  );
}

class CollaboratorsArea extends StatefulWidget {
  const CollaboratorsArea({super.key, required this.workspace, required this.repo});

  final Workspace workspace;
  final String repo;

  @override
  State<CollaboratorsArea> createState() => _CollaboratorsAreaState();
}

class _CollaboratorsAreaState extends State<CollaboratorsArea>
    with Loads<CollaboratorsArea, (List<RepoCollaborator>, List<RepoInvitation>)> {
  final _login = TextEditingController();
  var _role = 'write';
  var _busy = false;

  @override
  Future<(List<RepoCollaborator>, List<RepoInvitation>)> load() async {
    final admin = widget.workspace.backend.repoAdmin;
    return (await admin.collaborators(widget.repo), await admin.invitations(widget.repo));
  }

  @override
  void dispose() {
    _login.dispose();
    super.dispose();
  }

  Future<void> _invite() async {
    final login = _login.text.trim();
    if (login.isEmpty) {
      widget.workspace.notices.error('Type their GitHub username first.');
      return;
    }
    setState(() => _busy = true);
    if (await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.invite(widget.repo, login, _role),
      'Invited $login to ${widget.repo} as ${_roleName(_role)}.',
    )) {
      _login.clear();
    }
    if (mounted) setState(() => _busy = false);
    await reload();
  }

  Future<void> _setRole(RepoCollaborator person, String role) async {
    if (role == person.role) return;
    await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.setRole(widget.repo, person.login, role),
      '${person.login} is now ${_roleName(role)} on ${widget.repo}.',
    );
    await reload();
  }

  Future<void> _remove(RepoCollaborator person) async {
    final sure = await confirm(
      context,
      title: 'Remove ${person.login} from ${widget.repo}?',
      body:
          '${person.login} loses access to the repository at once. Invite them again to bring them back.',
      action: 'Remove',
    );
    if (!sure) return;
    await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.removeCollaborator(widget.repo, person.login),
      'Removed ${person.login} from ${widget.repo}.',
    );
    await reload();
  }

  Future<void> _cancel(RepoInvitation invite) async {
    final who = invite.login ?? 'this person';
    final sure = await confirm(
      context,
      title: 'Cancel the invitation for $who?',
      body: 'The invitation to ${widget.repo} stops working.',
      action: 'Cancel invitation',
    );
    if (!sure) return;
    await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.cancelInvitation(widget.repo, invite.id),
      'Cancelled the invitation for $who.',
    );
    await reload();
  }

  @override
  Widget build(BuildContext context) {
    final lists = loaded;
    return AreaColumn(
      title: 'Collaborators',
      note: 'People added to this repository itself, not through an organisation.',
      children: [
        ...loadState(context),
        if (lists != null) ...[
          if (lists.$1.isEmpty) const NoneYet('No collaborators yet.'),
          for (final person in lists.$1)
            SettingsRow(
              label: person.login,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  _RoleButton(
                    workspace: widget.workspace,
                    repo: widget.repo,
                    role: person.role,
                    onChosen: (role) => _setRole(person, role),
                  ),
                  const SizedBox(width: Space.sm),
                  LockedButton(
                    'Remove…',
                    workspace: widget.workspace,
                    repo: widget.repo,
                    tone: ButtonTone.destructive,
                    onPressed: () => _remove(person),
                  ),
                ],
              ),
            ),
          for (final invite in lists.$2)
            SettingsRow(
              label: invite.login ?? 'Someone',
              detail:
                  'Invited as ${_roleName(invite.role)} on ${isoDate(context, invite.createdAt)}',
              child: LockedButton(
                'Cancel invitation…',
                workspace: widget.workspace,
                repo: widget.repo,
                onPressed: () => _cancel(invite),
              ),
            ),
        ],
        AddRow(
          children: [
            Expanded(
              child: SettingsField(
                controller: _login,
                label: 'GitHub username',
                onSubmitted: (_) => _invite(),
              ),
            ),
            ChoiceStrip<String>(
              label: 'Role',
              values: const ['read', 'write', 'admin'],
              nameOf: _roleName,
              chosen: _role,
              onChosen: (role) => setState(() => _role = role),
            ),
            LockedButton(
              'Invite',
              workspace: widget.workspace,
              repo: widget.repo,
              tone: ButtonTone.primary,
              busy: _busy,
              onPressed: _invite,
            ),
          ],
        ),
      ],
    );
  }
}

class RulesetsArea extends StatefulWidget {
  const RulesetsArea({super.key, required this.workspace, required this.repo});

  final Workspace workspace;
  final String repo;

  @override
  State<RulesetsArea> createState() => _RulesetsAreaState();
}

class _RulesetsAreaState extends State<RulesetsArea> with Loads<RulesetsArea, List<RepoRuleset>> {
  var _requirePullRequest = true;
  var _blockForcePush = true;
  var _busy = false;
  // The ruleset whose rules show, by id.
  int? _viewing;

  @override
  Future<List<RepoRuleset>> load() => widget.workspace.backend.repoAdmin.rulesets(widget.repo);

  // What a person reads; the values themselves (active, evaluate, disabled) go to GitHub.
  static String _enforcementName(String enforcement) => switch (enforcement) {
    'active' => 'Rule is on',
    'evaluate' => 'Trial only',
    _ => 'Rule is off',
  };

  Future<void> _enforce(RepoRuleset ruleset, String enforcement) async {
    if (enforcement == ruleset.enforcement) return;
    if (enforcement == 'disabled') {
      final sure = await confirm(
        context,
        title: 'Turn off ${ruleset.name}?',
        body: 'Its rules stop applying to ${widget.repo} until it’s turned on again.',
        action: 'Turn off',
      );
      if (!sure) return;
    }
    await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.setEnforcement(widget.repo, ruleset.id, enforcement),
      '${ruleset.name}: ${_enforcementName(enforcement).toLowerCase()}.',
    );
    await reload();
  }

  Future<void> _protect() async {
    setState(() => _busy = true);
    await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.protectDefault(
        widget.repo,
        requirePullRequest: _requirePullRequest,
        blockForcePush: _blockForcePush,
      ),
      'Protected the default branch of ${widget.repo}.',
    );
    if (mounted) setState(() => _busy = false);
    await reload();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final rulesets = loaded;
    return AreaColumn(
      title: 'Rulesets',
      note: 'Rules for branches and tags, such as requiring a pull request before merging.',
      children: [
        ...loadState(context),
        if (rulesets != null && rulesets.isEmpty) const NoneYet('No rulesets yet.'),
        if (rulesets != null)
          for (final ruleset in rulesets) ...[
            SettingsRow(
              label: ruleset.name,
              detail: switch (ruleset.target) {
                null => null,
                final target => 'For ${_targetNames[target] ?? target}',
              },
              // Wraps, as the plain words are longer than the old ones.
              child: Wrap(
                spacing: Space.sm,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  LockedMenuButton(
                    _enforcementName(ruleset.enforcement),
                    workspace: widget.workspace,
                    repo: widget.repo,
                    entries: [
                      for (final each in const ['active', 'evaluate', 'disabled'])
                        MenuEntry(
                          _enforcementName(each),
                          () => _enforce(ruleset, each),
                          checked: each == ruleset.enforcement,
                          destructive: each == 'disabled',
                          // GitHub's own word, for those who look it up there.
                          hint: 'GitHub: $each',
                        ),
                    ],
                  ),
                  Semantics(
                    expanded: _viewing == ruleset.id,
                    child: LabelButton(
                      _viewing == ruleset.id ? 'Hide rules' : 'View rules',
                      onPressed: () =>
                          setState(() => _viewing = _viewing == ruleset.id ? null : ruleset.id),
                    ),
                  ),
                ],
              ),
            ),
            Reveal(
              open: _viewing == ruleset.id,
              child: RulesetDetail(
                key: ValueKey(ruleset.id),
                workspace: widget.workspace,
                repo: widget.repo,
                id: ruleset.id,
              ),
            ),
          ],
        const SizedBox(height: Space.lg),
        Text(
          'Protect the default branch',
          style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text),
        ),
        CheckboxListTile(
          contentPadding: EdgeInsets.zero,
          dense: true,
          value: _requirePullRequest,
          onChanged: (on) => setState(() => _requirePullRequest = on ?? false),
          title: Text(
            'Require a pull request before merging',
            style: TextStyle(fontSize: Font.ui, color: palette.text),
          ),
        ),
        CheckboxListTile(
          contentPadding: EdgeInsets.zero,
          dense: true,
          value: _blockForcePush,
          onChanged: (on) => setState(() => _blockForcePush = on ?? false),
          title: Text(
            'Stop history being rewritten',
            style: TextStyle(fontSize: Font.ui, color: palette.text),
          ),
          subtitle: Text(
            'Block force pushes',
            style: TextStyle(fontSize: Font.small, color: palette.muted),
          ),
        ),
        Align(
          alignment: Alignment.centerLeft,
          child: LockedButton(
            'Add ruleset',
            workspace: widget.workspace,
            repo: widget.repo,
            tone: ButtonTone.primary,
            busy: _busy,
            onPressed: _protect,
          ),
        ),
      ],
    );
  }
}

class DeployKeysArea extends StatefulWidget {
  const DeployKeysArea({super.key, required this.workspace, required this.repo});

  final Workspace workspace;
  final String repo;

  @override
  State<DeployKeysArea> createState() => _DeployKeysAreaState();
}

class _DeployKeysAreaState extends State<DeployKeysArea>
    with Loads<DeployKeysArea, List<RepoDeployKey>> {
  final _title = TextEditingController();
  final _key = TextEditingController();
  var _readOnly = true;
  var _busy = false;

  @override
  Future<List<RepoDeployKey>> load() => widget.workspace.backend.repoAdmin.deployKeys(widget.repo);

  @override
  void dispose() {
    _title.dispose();
    _key.dispose();
    super.dispose();
  }

  Future<void> _add() async {
    final title = _title.text.trim();
    final key = _key.text.trim();
    if (title.isEmpty || key.isEmpty) {
      widget.workspace.notices.error('Give the key a title and paste its public half.');
      return;
    }
    setState(() => _busy = true);
    if (await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.addDeployKey(
        widget.repo,
        title,
        key,
        readOnly: _readOnly,
      ),
      'Added the deploy key $title.',
    )) {
      _title.clear();
      _key.clear();
    }
    if (mounted) setState(() => _busy = false);
    await reload();
  }

  Future<void> _delete(RepoDeployKey key) async {
    final sure = await confirm(
      context,
      title: 'Delete the deploy key ${key.title}?',
      body:
          'Machines using it can no longer ${key.readOnly ? 'read' : 'read or push to'} ${widget.repo}.',
      action: 'Delete key',
    );
    if (!sure) return;
    await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.deleteDeployKey(widget.repo, key.id),
      'Deleted the deploy key ${key.title}.',
    );
    await reload();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final keys = loaded;
    return AreaColumn(
      title: 'Deploy keys',
      note: 'SSH keys that give one machine access to this repository alone.',
      children: [
        ...loadState(context),
        if (keys != null && keys.isEmpty) const NoneYet('No deploy keys yet.'),
        if (keys != null)
          for (final key in keys)
            SettingsRow(
              label: key.title,
              detail:
                  '${key.readOnly ? 'Read only' : 'Read and write'}, added ${isoDate(context, key.createdAt)}',
              child: LockedButton(
                'Delete…',
                workspace: widget.workspace,
                repo: widget.repo,
                onPressed: () => _delete(key),
              ),
            ),
        AddRow(
          children: [
            Expanded(
              child: SettingsField(controller: _title, label: 'Title', hint: 'Backup server'),
            ),
            Expanded(
              flex: 2,
              child: SettingsField(
                controller: _key,
                label: 'Public key',
                hint: 'ssh-ed25519 AAAA…',
                monospace: true,
              ),
            ),
          ],
        ),
        CheckboxListTile(
          contentPadding: EdgeInsets.zero,
          dense: true,
          value: !_readOnly,
          onChanged: (on) => setState(() => _readOnly = !(on ?? false)),
          title: Text(
            'Allow pushing',
            style: TextStyle(fontSize: Font.ui, color: palette.text),
          ),
          subtitle: Text(
            'A key that can push can change any branch the rules allow.',
            style: TextStyle(fontSize: Font.small, color: palette.muted),
          ),
        ),
        Align(
          alignment: Alignment.centerLeft,
          child: LockedButton(
            'Add key',
            workspace: widget.workspace,
            repo: widget.repo,
            tone: ButtonTone.primary,
            busy: _busy,
            onPressed: _add,
          ),
        ),
      ],
    );
  }
}
