// Settings → GitHub (docs/04 §2, §5): the work token; the repositories it mirrors, each with
// where it is linked, whether it is always editable and whether agents may write to it; a
// way to link another; and the admin token for the repository admin screens. Tokens
// go in masked fields, are cleared once saved, and are never shown, logged or copied.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github.dart';
import '../../rust/api/github_admin.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../confirm.dart';
import '../github/link_repos.dart';
import '../kit/popup.dart';
import '../kit/app_switch.dart';
import '../kit/tokens.dart';
import 'settings_parts.dart';

String _tokenWords(String token) => switch (token) {
  'saved' => 'Saved on this device',
  'session' => 'Kept until CortexMD quits, as this device has no credential store',
  _ => 'None yet',
};

// GitHub's new fine-grained token page, named and with the access the token needs
// filled in. The person still picks the repositories and presses Generate.
const newTokenUrl =
    'https://github.com/settings/personal-access-tokens/new?name=CortexMD'
    '&description=Issues%2C%20pull%20requests%20and%20branches%20from%20CortexMD'
    '&issues=write&pull_requests=write&contents=write&actions=write';

// The parts of the section that say on their own why they couldn't change.
enum _Part { token, repos, admin }

class GitHubSettingsSection extends StatefulWidget {
  const GitHubSettingsSection({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<GitHubSettingsSection> createState() => _GitHubSettingsSectionState();
}

class _GitHubSettingsSectionState extends State<GitHubSettingsSection>
    with Loads<GitHubSettingsSection, (GitHubSettings, AdminSettings)> {
  final _token = TextEditingController();
  final _adminToken = TextEditingController();
  final _problems = <_Part, String>{};
  var _busy = false;

  Backend get _backend => widget.workspace.backend;

  @override
  Future<(GitHubSettings, AdminSettings)> load() async =>
      (await _backend.github.settings(), await _backend.repoAdmin.settings());

  @override
  void dispose() {
    _token.clear();
    _adminToken.clear();
    _token.dispose();
    _adminToken.dispose();
    super.dispose();
  }

  // Says why `part` couldn't change, or nothing for null.
  void _tell(_Part part, String? problem) {
    if (!mounted || _problems[part] == problem) return;
    setState(() => problem == null ? _problems.remove(part) : _problems[part] = problem);
  }

  // Runs a change of `part` and says what it answers was done.
  Future<void> _run(
    _Part part,
    Future<String> Function() change, {
    bool removesAccount = false,
  }) async {
    if (_busy) return;
    setState(() => _busy = true);
    _tell(part, null);
    try {
      try {
        widget.workspace.notices.say(await change());
        await reload();
      } finally {
        // Whatever failed, the account may be another one now.
        await widget.workspace.githubSettingsChanged(removed: removesAccount && await _tokenGone());
      }
    } on Object catch (error) {
      _tell(part, failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  // Not when the credential store refused to forget it, which leaves the token in use.
  Future<bool> _tokenGone() async {
    try {
      return (await _backend.github.settings()).token == 'none';
    } on Object {
      return false;
    }
  }

  // Saves the token pasted in `field`, which empties once it is kept, unless another was
  // pasted meanwhile.
  Future<void> _save(
    _Part part,
    TextEditingController field,
    Future<String> Function(String) save,
  ) async {
    final token = field.text.trim();
    if (token.isEmpty) return _tell(part, 'Paste a token first.');
    await _run(part, () async {
      final done = await save(token);
      if (mounted && field.text.trim() == token) field.clear();
      return done;
    });
  }

  Future<void> _saveToken() async {
    final lost = await widget.workspace.keepReviews();
    if (!mounted) return;
    if (lost.isNotEmpty) {
      final sure = await confirm(
        context,
        title: 'Save this token?',
        body:
            'Your unsent review of ${lost.join(', ')} couldn’t be kept on this device. What you '
            'typed there may be lost, so copy it first.',
        action: 'Save token',
      );
      if (!sure || !mounted) return;
    }
    await _save(_Part.token, _token, (token) async {
      final settings = await _backend.github.setToken(token);
      return settings.repos.isEmpty
          ? 'GitHub token saved. Link a repository next.'
          : 'GitHub token saved. Bringing in issues.';
    });
  }

  Future<void> _removeToken() async {
    final sure = await confirm(
      context,
      title: 'Remove the GitHub token?',
      body:
          'Issues stop refreshing and edits wait until a token is added again. The issues '
          'already brought in stay. Review comments you haven’t sent are deleted from this '
          'device.',
      action: 'Remove token',
    );
    if (!sure || !mounted) return;
    await _run(_Part.token, () async {
      await _backend.github.removeToken();
      return 'GitHub token removed.';
    }, removesAccount: true);
  }

  Future<void> _saveAdminToken() => _save(_Part.admin, _adminToken, (token) async {
    await _backend.repoAdmin.setToken(token);
    return 'Admin token saved.';
  });

  Future<void> _removeAdminToken() async {
    final sure = await confirm(
      context,
      title: 'Remove the admin token?',
      body: 'Manage repository closes until an admin token is added again.',
      action: 'Remove token',
    );
    if (!sure || !mounted) return;
    await _run(_Part.admin, () async {
      await _backend.repoAdmin.removeToken();
      return 'Admin token removed.';
    });
  }

  void _setAgentRepos(List<String> repos) => _run(_Part.repos, () async {
    await _backend.github.setAgentRepos(repos);
    return 'Repositories saved.';
  });

  // The sections `repo` is linked in, as the sidebar names them: this device first, then spaces.
  String _linkedIn(GitHubSettings settings, String repo) {
    final workspace = widget.workspace;
    return [
      if (settings.localRepos.contains(repo))
        workspace.sidebar.section(localSection)?.name ?? 'This device',
      for (final space in workspace.spaces.value)
        if (space.repos.contains(repo)) space.name,
    ].join(', ');
  }

  // Each section keeps its own links, so this asks where first: this device, or a space the
  // user owns. With no such space it goes straight to this device.
  Future<void> _linkRepository(BuildContext button) async {
    final spaces = [
      for (final space in widget.workspace.spaces.value)
        if (space.role == 'owner' && !space.archived) space,
    ];
    var section = spaces.isEmpty ? localSection : null;
    if (section == null) {
      await showMenuFrom(button, [
        const MenuHeading('Link to'),
        MenuEntry('This device', () => section = localSection, icon: AppIcons.thisDevice),
        for (final space in spaces)
          MenuEntry(space.name, () => section = 'space:${space.slug}', icon: AppIcons.space),
      ]);
    }
    final chosen = section;
    if (chosen == null || !mounted) return;
    await showLinkRepos(context, widget.workspace, chosen);
    if (mounted) await reload();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final loaded = this.loaded;
    return SettingsSection(
      title: 'GitHub',
      note:
          'Bring issues from your repositories into CortexMD. Pages link to them, and edits '
          'reach GitHub the next time it syncs.',
      children: [
        ...loadState(context),
        if (loaded != null) ...[
          SettingsRow(
            label: 'Token',
            detail: _tokenWords(loaded.$1.token),
            child: loaded.$1.token == 'none'
                ? const SizedBox.shrink()
                : LabelButton(
                    'Remove…',
                    tone: ButtonTone.destructive,
                    busy: _busy,
                    onPressed: _removeToken,
                  ),
          ),
          SettingsRow(
            label: 'Need a token?',
            detail:
                'It needs read and write access to Issues, Pull requests, Contents and Actions '
                'on the repositories you link. The link fills these in.',
            child: LabelButton(
              'Make a token on GitHub',
              onPressed: () => widget.workspace.openOnGitHub(newTokenUrl),
            ),
          ),
          _TokenRow(
            controller: _token,
            label: loaded.$1.token == 'none' ? 'Token' : 'Replace the token',
            action: 'Save token',
            tone: ButtonTone.primary,
            busy: _busy,
            problem: _problems[_Part.token],
            onTyped: () => _tell(_Part.token, null),
            onSave: _saveToken,
          ),
          const SizedBox(height: Space.xl),
          SizedBox(
            width: double.infinity,
            child: Wrap(
              alignment: WrapAlignment.spaceBetween,
              crossAxisAlignment: WrapCrossAlignment.center,
              spacing: Space.sm,
              runSpacing: Space.sm,
              children: [
                Semantics(
                  header: true,
                  child: Text(
                    'Repositories',
                    style: TextStyle(
                      fontSize: Font.ui,
                      fontWeight: FontWeight.w600,
                      color: palette.text,
                    ),
                  ),
                ),
                Builder(
                  builder: (button) =>
                      LabelButton('Link a repository…', onPressed: () => _linkRepository(button)),
                ),
              ],
            ),
          ),
          Padding(
            padding: const EdgeInsets.only(top: Space.xs, bottom: Space.sm),
            child: Text(
              loaded.$1.repos.isEmpty
                  ? 'None yet. Link one to bring its issues into CortexMD.'
                  : 'Ones you don’t own are read only, so nothing changes on GitHub by '
                        'accident. Unlock one from the sidebar for 30 minutes, or make it '
                        'always editable here.',
              style: TextStyle(fontSize: Font.ui, height: 1.4, color: palette.muted),
            ),
          ),
          for (final repo in loaded.$1.repos)
            _RepoRow(
              key: ValueKey(repo),
              workspace: widget.workspace,
              repo: repo,
              linkedIn: _linkedIn(loaded.$1, repo),
              agents: loaded.$1.agentRepos.contains(repo),
              busy: _busy,
              onAgents: (on) => _setAgentRepos(
                on
                    ? [...loaded.$1.agentRepos, repo]
                    : [
                        for (final each in loaded.$1.agentRepos)
                          if (each != repo) each,
                      ],
              ),
              onProblem: (problem) => _tell(_Part.repos, problem),
            ),
          if (_problems[_Part.repos] case final problem?) FailureLine(problem),
          const SizedBox(height: Space.lg),
          SettingsRow(
            label: 'Admin token',
            detail: loaded.$2.token == 'none'
                ? 'For managing repositories: secrets, collaborators, rulesets and settings. '
                      'Keep it separate from the GitHub token.'
                : '${_tokenWords(loaded.$2.token)}${loaded.$2.login == null ? '' : ', as ${loaded.$2.login}'}',
            child: loaded.$2.token == 'none'
                ? const SizedBox.shrink()
                : LabelButton(
                    'Remove…',
                    tone: ButtonTone.destructive,
                    busy: _busy,
                    onPressed: _removeAdminToken,
                  ),
          ),
          _TokenRow(
            controller: _adminToken,
            label: loaded.$2.token == 'none' ? 'Admin token' : 'Replace the admin token',
            action: 'Save admin token',
            busy: _busy,
            problem: _problems[_Part.admin],
            onTyped: () => _tell(_Part.admin, null),
            onSave: _saveAdminToken,
          ),
        ],
      ],
    );
  }
}

// A masked field for a token with its Save, and under it why it wasn't saved.
class _TokenRow extends StatelessWidget {
  const _TokenRow({
    required this.controller,
    required this.label,
    required this.action,
    required this.busy,
    required this.problem,
    required this.onTyped,
    required this.onSave,
    this.tone = ButtonTone.quiet,
  });

  final TextEditingController controller;
  final String label;
  final String action;
  final ButtonTone tone;
  final bool busy;
  final String? problem;
  final VoidCallback onTyped;
  final Future<void> Function() onSave;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      AddRow(
        children: [
          Expanded(
            child: SettingsField(
              controller: controller,
              label: label,
              hint: 'github_pat_…',
              obscure: true,
              onChanged: (_) => onTyped(),
              onSubmitted: (_) => onSave(),
            ),
          ),
          LabelButton(action, tone: tone, busy: busy, onPressed: onSave),
        ],
      ),
      if (problem case final problem?) FailureLine(problem),
    ],
  );
}

// One linked repository: its name, where it is linked, and two labelled switches. "Always
// editable" follows the lock as it is now, so it is on for a repository the user owns.
class _RepoRow extends StatefulWidget {
  const _RepoRow({
    super.key,
    required this.workspace,
    required this.repo,
    required this.linkedIn,
    required this.agents,
    required this.busy,
    required this.onAgents,
    required this.onProblem,
  });

  final Workspace workspace;
  final String repo;
  final String linkedIn;
  final bool agents;
  final bool busy;
  final ValueChanged<bool> onAgents;
  final ValueChanged<String?> onProblem;

  @override
  State<_RepoRow> createState() => _RepoRowState();
}

class _RepoRowState extends State<_RepoRow> {
  var _switching = false;

  Future<void> _setAlwaysEditable(bool always) async {
    setState(() => _switching = true);
    widget.onProblem(null);
    try {
      await widget.workspace.repoLocks.setAlwaysEditable(widget.repo, always: always);
      widget.workspace.notices.say(
        always ? '${widget.repo} is always editable.' : '${widget.repo} is read only.',
      );
    } on Object catch (error) {
      widget.onProblem('Couldn’t change ${widget.repo}. ${failureWords(error)}');
    } finally {
      if (mounted) setState(() => _switching = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(top: Space.sm),
      child: DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: palette.border),
        ),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(Space.lg, Space.md, Space.lg, Space.xs),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                widget.repo,
                style: TextStyle(
                  fontSize: Font.ui,
                  fontWeight: FontWeight.w600,
                  color: palette.text,
                ),
              ),
              Text(
                'Linked in: ${widget.linkedIn}',
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
              ValueListenableBuilder(
                valueListenable: widget.workspace.repoLocks.states,
                builder: (context, _, _) {
                  final reason = widget.workspace.repoLocks.of(widget.repo)?.reason;
                  final always = reason == 'owned' || reason == 'alwaysEditable';
                  return SettingsRow(
                    label: 'Always editable',
                    detail: always
                        ? 'Changes reach GitHub without unlocking.'
                        : 'Read only until you unlock it for 30 minutes.',
                    child: AppSwitch(
                      value: always,
                      onChanged: _switching || reason == null ? null : _setAlwaysEditable,
                    ),
                  );
                },
              ),
              SettingsRow(
                label: 'Agents can write',
                detail: widget.agents
                    ? 'Agents may file and edit issues here.'
                    : 'Agents can only read it.',
                child: AppSwitch(
                  value: widget.agents,
                  onChanged: widget.busy ? null : widget.onAgents,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
