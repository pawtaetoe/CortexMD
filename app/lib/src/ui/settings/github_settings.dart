// Settings → GitHub (docs/04 §2, §5): the work token and the repositories it mirrors, which
// of them agents may write to, and the admin token for the repository admin screens. Tokens
// go in masked fields, are cleared once sent, and are never shown, logged or copied.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github.dart';
import '../../rust/api/github_admin.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../confirm.dart';
import '../popup.dart';
import '../tokens.dart';
import 'settings_parts.dart';

String _tokenWords(String token) => switch (token) {
  'saved' => 'Saved on this device',
  'session' => 'Kept until CortexMD quits, as this device has no credential store',
  _ => 'None yet',
};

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
  final _repo = TextEditingController();
  String? _problem;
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
    _repo.dispose();
    super.dispose();
  }

  // Runs a settings change; the token fields are cleared whatever happens.
  Future<void> _run(Future<void> Function() change, String done) async {
    setState(() {
      _busy = true;
      _problem = null;
    });
    try {
      await change();
      widget.workspace.notices.say(done);
      await reload();
      widget.workspace.issues.open();
    } on Object catch (error) {
      if (mounted) setState(() => _problem = failureWords(error));
    } finally {
      _token.clear();
      _adminToken.clear();
      if (mounted) setState(() => _busy = false);
    }
  }

  void _saveToken() {
    if (_token.text.trim().isEmpty) return;
    final token = _token.text.trim();
    _run(() => _backend.github.setToken(token), 'GitHub token saved. Bringing in issues.');
  }

  Future<void> _removeToken() async {
    final sure = await confirm(
      context,
      title: 'Remove the GitHub token?',
      body:
          'Issues stop refreshing and edits wait until a token is added again. The issues '
          'already brought in stay.',
      action: 'Remove token',
    );
    if (sure) await _run(_backend.github.removeToken, 'GitHub token removed.');
  }

  void _saveAdminToken() {
    if (_adminToken.text.trim().isEmpty) return;
    final token = _adminToken.text.trim();
    _run(() => _backend.repoAdmin.setToken(token), 'Admin key saved.');
  }

  Future<void> _removeAdminToken() async {
    final sure = await confirm(
      context,
      title: 'Remove the admin key?',
      body: 'The repository admin screens close until an admin key is added again.',
      action: 'Remove token',
    );
    if (sure) await _run(_backend.repoAdmin.removeToken, 'Admin key removed.');
  }

  void _setRepos(List<String> repos, {bool agents = false}) =>
      _run(() => _backend.github.setRepos(repos, agents: agents), 'Repositories saved.');

  void _addRepo(GitHubSettings settings, String repo) {
    if (repo.isEmpty || settings.repos.contains(repo)) return;
    _repo.clear();
    _setRepos([...settings.repos, repo]);
  }

  Future<void> _pick(BuildContext anchor, GitHubSettings settings) async {
    final RepoChoices choices;
    try {
      choices = await _backend.github.availableRepos();
    } on Object catch (error) {
      setState(() => _problem = failureWords(error));
      return;
    }
    final unpicked = choices.repos.where((repo) => !settings.repos.contains(repo.name)).toList();
    if (choices.problem != null || unpicked.isEmpty) {
      setState(
        () => _problem = choices.problem != null
            ? 'Couldn’t list your repositories. Type the name as owner/repository.'
            : 'Every repository this token reaches is already chosen.',
      );
      return;
    }
    if (!anchor.mounted) return;
    await showMenuFrom(anchor, [
      for (final repo in unpicked.take(12))
        MenuEntry(
          '${repo.name}${repo.private ? ' (private)' : ''}',
          () => _addRepo(settings, repo.name),
        ),
    ]);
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
          Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(
                child: SettingsField(
                  controller: _token,
                  label: loaded.$1.token == 'none' ? 'Everyday key' : 'Replace the everyday key',
                  hint: 'github_pat_…',
                  obscure: true,
                  onSubmitted: (_) => _saveToken(),
                ),
              ),
              const SizedBox(width: Space.sm),
              LabelButton(
                'Save token',
                tone: ButtonTone.primary,
                busy: _busy,
                onPressed: _saveToken,
              ),
            ],
          ),
          const SizedBox(height: Space.lg),
          Text(
            'Repositories',
            style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text),
          ),
          if (loaded.$1.repos.isEmpty)
            Padding(
              padding: const EdgeInsets.only(top: Space.xs),
              child: Text(
                'None yet. Add one to bring in its issues.',
                style: TextStyle(fontSize: Font.ui, color: palette.muted),
              ),
            ),
          for (final repo in loaded.$1.repos)
            SettingsRow(
              label: repo,
              detail: loaded.$1.agentRepos.contains(repo)
                  ? 'Agents may file and edit issues here'
                  : null,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Tooltip(
                    message: 'Agents may write here',
                    child: Switch(
                      value: loaded.$1.agentRepos.contains(repo),
                      activeTrackColor: palette.accentFill,
                      onChanged: _busy
                          ? null
                          : (on) => _setRepos(
                              on
                                  ? [...loaded.$1.agentRepos, repo]
                                  : [
                                      for (final each in loaded.$1.agentRepos)
                                        if (each != repo) each,
                                    ],
                              agents: true,
                            ),
                    ),
                  ),
                  const SizedBox(width: Space.sm),
                  LabelButton(
                    'Remove',
                    onPressed: () => _setRepos([
                      for (final each in loaded.$1.repos)
                        if (each != repo) each,
                    ]),
                  ),
                ],
              ),
            ),
          const SizedBox(height: Space.sm),
          Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(
                child: SettingsField(
                  controller: _repo,
                  label: 'Add a repository',
                  hint: 'owner/name',
                  onSubmitted: (text) => _addRepo(loaded.$1, text.trim()),
                ),
              ),
              const SizedBox(width: Space.sm),
              LabelButton(
                'Add',
                busy: _busy,
                onPressed: () => _addRepo(loaded.$1, _repo.text.trim()),
              ),
              const SizedBox(width: Space.sm),
              if (loaded.$1.token != 'none')
                Builder(
                  builder: (anchor) =>
                      LabelButton('Pick…', onPressed: () => _pick(anchor, loaded.$1)),
                ),
            ],
          ),
          const SizedBox(height: Space.lg),
          SettingsRow(
            label: 'Admin key',
            detail: loaded.$2.token == 'none'
                ? 'For managing repositories: secrets, collaborators, rulesets and settings. '
                      'Keep it separate from the everyday key.'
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
          Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(
                child: SettingsField(
                  controller: _adminToken,
                  label: loaded.$2.token == 'none' ? 'Admin key' : 'Replace the admin key',
                  hint: 'github_pat_…',
                  obscure: true,
                  onSubmitted: (_) => _saveAdminToken(),
                ),
              ),
              const SizedBox(width: Space.sm),
              LabelButton('Save admin key', busy: _busy, onPressed: _saveAdminToken),
            ],
          ),
        ],
        if (_problem != null) FailureLine(_problem!),
      ],
    );
  }
}
