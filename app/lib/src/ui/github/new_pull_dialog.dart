// New pull request (Phase D), as on github.com: a base and a compare branch, a title that
// starts from the branch's name, a description and a draft switch. It opens from a branch's
// row, from the Pull requests list and from the banner for a branch just pushed. Live, so
// offline it says so in words. Once made, the pull request opens beside the list.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github_live.dart';
import '../../state/workspace.dart';
import '../kit/app_select.dart';
import '../kit/buttons.dart';
import '../kit/popup.dart';
import '../settings/settings_parts.dart';
import '../kit/skeleton.dart';
import '../kit/app_switch.dart';
import '../kit/tokens.dart';
import 'branch_actions.dart';
import 'lock_parts.dart';
import 'lock_scope.dart';

// `head` and `base` start the pickers. `onMade` hears of the pull request once it is made, even
// when the dialog was closed meanwhile.
Future<void> showNewPull(
  BuildContext context,
  Workspace workspace, {
  required String section,
  required List<String> repos,
  required String repo,
  String? head,
  String? base,
  VoidCallback? onMade,
}) => showPanel<void>(
  context,
  (context) => _NewPullPanel(
    workspace: workspace,
    section: section,
    repos: repos,
    repo: repo,
    head: head,
    base: base,
    onMade: onMade,
  ),
);

// "feature/week-view" → "Feature/week view": GitHub's first guess at a title.
String titleFromBranch(String branch) {
  final spaced = branch.replaceAll(RegExp('[-_]+'), ' ').trim();
  return spaced.isEmpty ? spaced : spaced[0].toUpperCase() + spaced.substring(1);
}

// GitHub lists no branches for an empty repository, or briefly after a first push.
String _noBranches(String repo) =>
    'GitHub doesn’t list any branches of $repo yet. Try again in a moment.';

// Makes the pull request and reads `section`'s list again; returns its name.
Future<String> _makePull(
  Workspace workspace, {
  required String section,
  required String repo,
  required String base,
  required String head,
  required String title,
  required String body,
  required bool draft,
}) async {
  final pull = await workspace.backend.github.createPull(
    repo,
    base,
    head,
    title,
    body,
    draft: draft,
  );
  workspace.pullsOf(section).mirrorChanged();
  return pull;
}

// Makes the pull request for the pushed `branch` with the dialog's defaults: the repository's
// default branch as base, a title from the branch's name, no description and not a draft. Opens
// it beside `section`'s list and returns its name, or null with the reason in a notice.
Future<String?> createPullQuickly(
  Workspace workspace, {
  required String section,
  required BranchInfo branch,
}) async {
  try {
    final branches = await workspace.backend.github.branches(branch.repo);
    if (branches.isEmpty) {
      workspace.notices.error(_noBranches(branch.repo));
      return null;
    }
    final base = branches.where((each) => each.isDefault).firstOrNull?.name;
    if (base == null || base == branch.name) {
      workspace.notices.error(
        'There is no other branch to compare ${branch.name} with. Use Edit first… to choose one.',
      );
      return null;
    }
    final pull = await _makePull(
      workspace,
      section: section,
      repo: branch.repo,
      base: base,
      head: branch.name,
      title: titleFromBranch(branch.name),
      body: '',
      draft: false,
    );
    workspace.openPull(section, pull);
    return pull;
  } on Object catch (error) {
    workspace.notices.error(failureWords(error));
    return null;
  }
}

class _NewPullPanel extends StatefulWidget {
  const _NewPullPanel({
    required this.workspace,
    required this.section,
    required this.repos,
    required this.repo,
    required this.head,
    required this.base,
    required this.onMade,
  });

  final Workspace workspace;
  final String section;
  final List<String> repos;
  final String repo;
  final String? head;
  final String? base;
  final VoidCallback? onMade;

  @override
  State<_NewPullPanel> createState() => _NewPullPanelState();
}

class _NewPullPanelState extends State<_NewPullPanel> with RunsBusy<_NewPullPanel> {
  final _title = TextEditingController();
  final _body = TextEditingController();
  late var _repo = widget.repo;
  // Null while the branches are read.
  List<BranchInfo>? _branches;
  String? _base;
  String? _head;
  var _draft = false;
  var _titled = false;
  // Whether the branches couldn't be read, so there is nothing to pick from.
  var _unread = false;

  @override
  void initState() {
    super.initState();
    _read();
  }

  @override
  void dispose() {
    _title.dispose();
    _body.dispose();
    super.dispose();
  }

  Future<void> _read() async {
    setState(() {
      _branches = null;
      _base = null;
      _head = null;
      failure = null;
      _unread = false;
    });
    try {
      final branches = await widget.workspace.backend.github.branches(_repo);
      if (!mounted) return;
      if (branches.isEmpty) {
        setState(() {
          _branches = branches;
          _unread = true;
          failure = _noBranches(_repo);
        });
        return;
      }
      final names = [for (final each in branches) each.name];
      final fallback =
          branches.where((each) => each.isDefault).firstOrNull?.name ?? names.firstOrNull;
      setState(() {
        _branches = branches;
        _base = names.contains(widget.base) ? widget.base : fallback;
        _head = names.contains(widget.head)
            ? widget.head
            : names.where((each) => each != _base).firstOrNull;
        _suggest();
      });
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _branches = const [];
        _unread = true;
        failure = failureWords(error);
      });
    }
  }

  // The title follows the compare branch until the user writes their own.
  void _suggest() {
    final head = _head;
    if (!_titled && head != null) _title.text = titleFromBranch(head);
  }

  bool get _same => _base != null && _base == _head;

  Future<void> _create() async {
    final (base, head) = (_base, _head);
    final title = _title.text.trim();
    if (base == null || head == null || !widget.workspace.repoLocks.editable(_repo)) return;
    if (title.isEmpty) {
      setState(() => failure = 'Give the pull request a title.');
      return;
    }
    final (workspace, section) = (widget.workspace, widget.section);
    await runInPanel(
      workspace.notices,
      () async {
        final pull = await _makePull(
          workspace,
          section: section,
          repo: _repo,
          base: base,
          head: head,
          title: title,
          body: _body.text,
          draft: _draft,
        );
        widget.onMade?.call();
        Future<void> open() async => workspace.openPull(section, pull);
        if (mounted && panelOpen(context)) return open();
        // Closed meanwhile, the user has moved on: it is only said.
        workspace.notices.say(
          'Created the pull request “$title”.',
          actionLabel: 'Open',
          action: open,
        );
      },
      doing: 'create the pull request “$title”',
      bare: true,
    );
  }

  @override
  Widget build(BuildContext context) {
    final branches = _branches;
    final names = [for (final each in branches ?? const <BranchInfo>[]) each.name];
    return PanelCard(
      label: 'New pull request',
      width: 520,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('New pull request', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.md),
            if (widget.repos.length > 1) ...[
              AppSelect<String>(
                label: 'Repository',
                value: _repo,
                options: [for (final repo in widget.repos) AppSelectOption(repo, repo)],
                onChanged: (repo) {
                  // Reading again would drop the branches picked.
                  if (repo == _repo) return;
                  _repo = repo;
                  _read();
                },
              ),
              const SizedBox(height: Space.md),
            ],
            if (branches == null)
              const Skeleton(label: 'Reading branches', rows: 2)
            else if (_unread)
              Align(
                alignment: Alignment.centerLeft,
                child: LabelButton('Try again', onPressed: _read),
              )
            else ...[
              Wrap(
                spacing: Space.lg,
                runSpacing: Space.md,
                children: [
                  BranchPicker(
                    label: 'Base',
                    chosen: _base,
                    branches: names,
                    onChosen: (branch) => setState(() => _base = branch),
                  ),
                  BranchPicker(
                    label: 'Compare',
                    chosen: _head,
                    branches: names,
                    onChosen: (branch) => setState(() {
                      _head = branch;
                      _suggest();
                    }),
                  ),
                ],
              ),
              if (_same) const FailureLine('Choose two different branches.'),
              const SizedBox(height: Space.md),
              SettingsField(
                controller: _title,
                label: 'Title',
                autofocus: true,
                onSubmitted: (_) => _create(),
                onChanged: (_) => _titled = true,
              ),
              const SizedBox(height: Space.md),
              SettingsField(
                controller: _body,
                label: 'Description',
                hint: 'Optional',
                minLines: 4,
                maxLines: 10,
              ),
              SettingsRow(
                label: 'Draft',
                detail: 'A draft can’t be merged until it is marked ready.',
                child: AppSwitch(value: _draft, onChanged: (on) => setState(() => _draft = on)),
              ),
            ],
            if (failure != null) FailureLine(failure!),
            ReadOnlyNote(workspace: widget.workspace, repo: _repo),
            const SizedBox(height: Space.lg),
            PanelFooter.custom(
              primary: LockedButton(
                'Create pull request',
                workspace: widget.workspace,
                repo: _repo,
                tone: ButtonTone.primary,
                busy: busy,
                onPressed: _head == null || _same ? null : _create,
              ),
            ),
          ],
        ),
      ),
    );
  }
}
