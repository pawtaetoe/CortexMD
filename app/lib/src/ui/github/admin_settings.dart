// A repository's settings (docs/04 §5): description and topics, default branch, features,
// merge buttons, visibility and archiving. Making it public or archiving it needs its name
// typed; making it private asks first.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github_admin.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../confirm.dart';
import '../popup.dart';
import '../pressable.dart';
import '../settings/settings_parts.dart';
import '../tokens.dart';
import 'admin_view.dart';

class RepoSettingsArea extends StatefulWidget {
  const RepoSettingsArea({super.key, required this.workspace, required this.repo});

  final Workspace workspace;
  final String repo;

  @override
  State<RepoSettingsArea> createState() => _RepoSettingsAreaState();
}

class _RepoSettingsAreaState extends State<RepoSettingsArea>
    with Loads<RepoSettingsArea, RepoSettingsView> {
  final _description = TextEditingController();
  final _topics = TextEditingController();

  @override
  Future<RepoSettingsView> load() async {
    final view = await widget.workspace.backend.repoAdmin.repoSettings(widget.repo);
    _description.text = view.description ?? '';
    _topics.text = view.topics.join(', ');
    return view;
  }

  @override
  void dispose() {
    _description.dispose();
    _topics.dispose();
    super.dispose();
  }

  Future<void> _change(RepoSettingsChange change, String done) async {
    try {
      final view = await widget.workspace.backend.repoAdmin.updateRepo(widget.repo, change);
      if (mounted) setState(() => loaded = view);
      widget.workspace.notices.say(done);
    } on Object catch (error) {
      widget.workspace.notices.error(failureWords(error));
    }
  }

  Future<void> _visibility(RepoSettingsView view, String to) async {
    if (to == view.visibility) return;
    final sure = to == 'public'
        ? await confirmTyped(
            context,
            title: 'Make ${widget.repo} public?',
            body:
                'Anyone on the internet can see its code, issues and history, including '
                'anything committed in the past.',
            action: 'Make public',
            name: widget.repo,
          )
        : await confirm(
            context,
            title: 'Make ${widget.repo} $to?',
            body:
                'Only people with access can see it. Stars and watchers from others are lost, '
                'and copies of a public repository stay public.',
            action: 'Make $to',
          );
    if (sure) await _change(RepoSettingsChange(visibility: to), '${widget.repo} is now $to.');
  }

  Future<void> _archive() async {
    final sure = await confirmTyped(
      context,
      title: 'Archive ${widget.repo}?',
      body:
          'It becomes read only: no pushes, issues or pull requests until it’s unarchived on '
          'GitHub.',
      action: 'Archive',
      name: widget.repo,
    );
    if (!sure) return;
    await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.archive(widget.repo),
      'Archived ${widget.repo}.',
    );
    await reload();
  }

  Widget _toggle(
    String label,
    bool value,
    RepoSettingsChange Function(bool on) change, {
    String? detail,
  }) {
    final palette = Palette.of(context);
    return SettingsRow(
      label: label,
      detail: detail,
      child: Switch(
        value: value,
        activeTrackColor: palette.accentFill,
        onChanged: (on) => _change(change(on), on ? '$label on.' : '$label off.'),
      ),
    );
  }

  Widget _menu<T>(
    String label,
    String current,
    List<String> choices,
    ValueChanged<String> onChosen,
  ) {
    final palette = Palette.of(context);
    return SettingsRow(
      label: label,
      child: Builder(
        builder: (context) => Pressable(
          label: '$label: $current',
          onPressed: () => showMenuFrom(context, [
            for (final each in choices)
              MenuEntry(each, () => onChosen(each), checked: each == current),
          ]),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                current,
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
              Icon(Icons.expand_more, size: 16, color: palette.muted),
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final view = loaded;
    return AreaColumn(
      title: 'Settings',
      note: 'How the repository shows on GitHub and what it allows.',
      children: [
        ...loadState(context),
        if (view != null) ...[
          AddRow(
            children: [
              Expanded(
                child: SettingsField(controller: _description, label: 'Description'),
              ),
              LabelButton(
                'Save',
                onPressed: () => _change(
                  RepoSettingsChange(description: _description.text.trim()),
                  'Saved the description.',
                ),
              ),
            ],
          ),
          AddRow(
            children: [
              Expanded(
                child: SettingsField(controller: _topics, label: 'Topics', hint: 'notes, markdown'),
              ),
              LabelButton(
                'Save',
                onPressed: () => adminAct(
                  widget.workspace,
                  () => widget.workspace.backend.repoAdmin.setTopics(widget.repo, [
                    for (final topic in _topics.text.split(','))
                      if (topic.trim().isNotEmpty) topic.trim(),
                  ]),
                  'Saved the topics.',
                ),
              ),
            ],
          ),
          const SizedBox(height: Space.md),
          _menu('Default branch', view.defaultBranch, view.branches, (branch) {
            _change(
              RepoSettingsChange(defaultBranch: branch),
              'The default branch is now $branch.',
            );
          }),
          _menu('Visibility', view.visibility, const [
            'public',
            'private',
          ], (to) => _visibility(view, to)),
          _toggle('Issues', view.hasIssues, (on) => RepoSettingsChange(hasIssues: on)),
          _toggle('Wiki', view.hasWiki, (on) => RepoSettingsChange(hasWiki: on)),
          _toggle('Projects', view.hasProjects, (on) => RepoSettingsChange(hasProjects: on)),
          _toggle(
            'Discussions',
            view.hasDiscussions,
            (on) => RepoSettingsChange(hasDiscussions: on),
          ),
          _toggle(
            'Keep each step when merging',
            view.allowMergeCommit,
            (on) => RepoSettingsChange(allowMergeCommit: on),
            detail: 'Merge commits',
          ),
          _toggle(
            'Squash merging',
            view.allowSquashMerge,
            (on) => RepoSettingsChange(allowSquashMerge: on),
          ),
          _toggle(
            'Rebase merging',
            view.allowRebaseMerge,
            (on) => RepoSettingsChange(allowRebaseMerge: on),
          ),
          _toggle(
            'Delete branches after merging',
            view.deleteBranchOnMerge,
            (on) => RepoSettingsChange(deleteBranchOnMerge: on),
          ),
          const SizedBox(height: Space.lg),
          SettingsRow(
            label: view.archived ? 'Archived' : 'Archive this repository',
            detail: view.archived ? 'Unarchive it on GitHub.' : 'Makes it read only.',
            child: view.archived
                ? const SizedBox.shrink()
                : LabelButton('Archive…', tone: ButtonTone.destructive, onPressed: _archive),
          ),
        ],
      ],
    );
  }
}
