// New issue, and Task to Issue (docs/04 §4): a title, prefilled from a task's text, and a
// body for one of the mirrored repositories. The issue queues under a local name and reaches
// GitHub on the next refresh; it opens beside the listing.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github.dart';
import '../../state/issues_state.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../kit/popup.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';
import 'lock_parts.dart';
import 'lock_scope.dart';

// The queued issue's local name, or null when cancelled.
Future<QueuedWrite?> showNewIssue(
  BuildContext context,
  Workspace workspace,
  IssuesState issues, {
  String title = '',
}) => showPanel<QueuedWrite>(
  context,
  (context) => _NewIssuePanel(workspace: workspace, issues: issues, title: title),
);

class _NewIssuePanel extends StatefulWidget {
  const _NewIssuePanel({required this.workspace, required this.issues, required this.title});

  final Workspace workspace;
  // The section the issue is made in, whose repositories it chooses from.
  final IssuesState issues;
  final String title;

  @override
  State<_NewIssuePanel> createState() => _NewIssuePanelState();
}

class _NewIssuePanelState extends State<_NewIssuePanel> {
  late final _title = TextEditingController(text: widget.title);
  final _body = TextEditingController();
  late final _repos = widget.issues.repos.value;
  // The listing's repository filter to begin with, else the first repository that takes writes.
  late String? _repo = startRepo(widget.workspace, _repos, widget.issues.repo.value);
  String? _failure;
  var _busy = false;

  @override
  void dispose() {
    _title.dispose();
    _body.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    final repo = _repo;
    final title = _title.text.trim();
    if (repo == null || !widget.workspace.repoLocks.editable(repo)) return;
    if (title.isEmpty) {
      setState(() => _failure = 'Give the issue a title.');
      return;
    }
    setState(() {
      _busy = true;
      _failure = null;
    });
    try {
      final queued = await widget.workspace.backend.github.createIssue(repo, title, _body.text);
      final issues = widget.issues;
      if (issues.repo.value == null || issues.repo.value == repo) {
        issues.selected.value = queued.target;
        issues.mirrorChanged();
      }
      widget.workspace.notices.say('Queued “$title”. It reaches GitHub the next time it syncs.');
      if (mounted) Navigator.of(context).pop(queued);
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return PanelCard(
      label: 'New issue',
      width: 480,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('New issue', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.md),
            if (_repos.length > 1 && _repo != null) ...[
              ChoiceStrip<String>(
                label: 'Repository',
                values: _repos,
                nameOf: (repo) => repo,
                chosen: _repo!,
                onChosen: (repo) => setState(() => _repo = repo),
              ),
              const SizedBox(height: Space.md),
            ],
            SettingsField(
              controller: _title,
              label: 'Title',
              autofocus: true,
              onSubmitted: (_) => _create(),
            ),
            const SizedBox(height: Space.md),
            SettingsField(controller: _body, label: 'Description', hint: 'Optional'),
            if (_failure != null) FailureLine(_failure!),
            ReadOnlyNote(workspace: widget.workspace, repo: _repo),
            const SizedBox(height: Space.xl),
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                LabelButton('Cancel', onPressed: () => Navigator.of(context).pop()),
                const SizedBox(width: Space.sm),
                LockedButton(
                  'Create issue',
                  workspace: widget.workspace,
                  repo: _repo,
                  tone: ButtonTone.primary,
                  busy: _busy,
                  onPressed: _repo == null ? null : _create,
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
