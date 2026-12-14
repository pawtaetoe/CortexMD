// A section's repository links, from its ⋯ menu: Link repositories… picks from what the
// everyday token reaches or takes a typed owner/name, and Unlink drops one. Local links live
// on this device; a space's live on the server, where only its owner may change them.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../popup.dart';
import '../pressable.dart';
import '../settings/settings_parts.dart';
import '../tokens.dart';

// The most suggestions listed; a typed name reaches the rest.
const _listed = 30;

// The menu entries that change what `section` links: one to link, one per repository to unlink.
List<MenuEntry> linkMenuEntries(BuildContext context, Workspace workspace, String section) => [
  MenuEntry('Link repositories…', () => showLinkRepos(context, workspace, section)),
  for (final repo in workspace.links.of(section))
    MenuEntry('Unlink $repo', () => workspace.unlinkRepo(section, repo)),
];

Future<void> showLinkRepos(BuildContext context, Workspace workspace, String section) =>
    showPanel<void>(context, (context) => _LinkRepos(workspace: workspace, section: section));

class _LinkRepos extends StatefulWidget {
  const _LinkRepos({required this.workspace, required this.section});

  final Workspace workspace;
  final String section;

  @override
  State<_LinkRepos> createState() => _LinkReposState();
}

class _LinkReposState extends State<_LinkRepos> {
  late final Future<RepoChoices> _choices = widget.workspace.backend.github.availableRepos();
  final _typed = TextEditingController();
  final _picked = <String>{};
  String? _failure;
  var _busy = false;

  List<String> get _linked => widget.workspace.links.of(widget.section);

  @override
  void dispose() {
    _typed.dispose();
    super.dispose();
  }

  Future<void> _link() async {
    final typed = _typed.text.trim();
    final names = [..._picked, if (typed.isNotEmpty && !_picked.contains(typed)) typed];
    if (names.isEmpty) {
      setState(() => _failure = 'Pick a repository, or type its name as owner/repository.');
      return;
    }
    setState(() {
      _busy = true;
      _failure = null;
    });
    try {
      await widget.workspace.linkRepos(widget.section, names);
      if (mounted) Navigator.of(context).pop();
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final name = widget.workspace.sidebar.section(widget.section)?.name ?? 'Local';
    final title = 'Link repositories to $name';
    return PanelCard(
      label: title,
      width: 480,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading(title, onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.xs),
            Text(
              widget.section == 'local'
                  ? 'Their issues come in on this device.'
                  : 'Everyone in $name sees these repositories. Each member adds their own '
                        'GitHub token to bring in the issues.',
              style: TextStyle(fontSize: Font.small, height: 1.5, color: palette.muted),
            ),
            const SizedBox(height: Space.lg),
            FutureBuilder<RepoChoices>(
              future: _choices,
              builder: (context, snapshot) {
                final choices = snapshot.data;
                if (choices == null && !snapshot.hasError) {
                  // Room for two rows while they load, so the panel doesn't jump.
                  return const SizedBox(height: 2 * 44);
                }
                final unlinked = [
                  for (final repo in choices?.repos ?? const <RepoChoice>[])
                    if (!_linked.contains(repo.name)) repo,
                ];
                if (snapshot.hasError || choices?.problem != null) {
                  return Text(
                    'Couldn’t list your repositories. Type the name as owner/repository.',
                    style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
                  );
                }
                if (unlinked.isEmpty) return const SizedBox.shrink();
                return ConstrainedBox(
                  constraints: const BoxConstraints(maxHeight: 280),
                  child: ListView(
                    shrinkWrap: true,
                    children: [
                      for (final repo in unlinked.take(_listed))
                        _RepoRow(
                          repo: repo,
                          picked: _picked.contains(repo.name),
                          onToggle: () => setState(
                            () => _picked.contains(repo.name)
                                ? _picked.remove(repo.name)
                                : _picked.add(repo.name),
                          ),
                        ),
                    ],
                  ),
                );
              },
            ),
            const SizedBox(height: Space.md),
            SettingsField(
              controller: _typed,
              label: 'Or type a repository',
              hint: 'owner/name',
              onSubmitted: (_) => _link(),
            ),
            if (_failure != null) FailureLine(_failure!),
            const SizedBox(height: Space.xl),
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                LabelButton('Cancel', onPressed: _busy ? null : () => Navigator.of(context).pop()),
                const SizedBox(width: Space.sm),
                LabelButton('Link', tone: ButtonTone.primary, busy: _busy, onPressed: _link),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

class _RepoRow extends StatelessWidget {
  const _RepoRow({required this.repo, required this.picked, required this.onToggle});

  final RepoChoice repo;
  final bool picked;
  final VoidCallback onToggle;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: onToggle,
      selected: picked,
      label: '${repo.name}${repo.private ? ', private' : ''}',
      padding: const EdgeInsets.all(Space.sm),
      child: ExcludeSemantics(
        child: Row(
          children: [
            Icon(
              picked ? Icons.check_box : Icons.check_box_outline_blank,
              size: 18,
              color: picked ? palette.accent : palette.muted,
            ),
            const SizedBox(width: Space.sm),
            Expanded(
              child: Text(
                repo.name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
            ),
            if (repo.private) Icon(Icons.lock_outline, size: 14, color: palette.faint),
          ],
        ),
      ),
    );
  }
}
