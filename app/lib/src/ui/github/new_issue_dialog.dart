// New issue, and Task to Issue (docs/04 §4): a title, prefilled from a task's text, and a
// body for one of the mirrored repositories. The issue queues under a local name and reaches
// GitHub on the next refresh; it opens beside the listing.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../choice_strip.dart';
import '../popup.dart';
import '../settings/settings_parts.dart';
import '../tokens.dart';

// The queued issue's local name, or null when cancelled.
Future<QueuedWrite?> showNewIssue(BuildContext context, Workspace workspace, {String title = ''}) =>
    showPanel<QueuedWrite>(
      context,
      (context) => _NewIssuePanel(workspace: workspace, title: title),
    );

class _NewIssuePanel extends StatefulWidget {
  const _NewIssuePanel({required this.workspace, required this.title});

  final Workspace workspace;
  final String title;

  @override
  State<_NewIssuePanel> createState() => _NewIssuePanelState();
}

class _NewIssuePanelState extends State<_NewIssuePanel> {
  late final _title = TextEditingController(text: widget.title);
  final _body = TextEditingController();
  late String? _repo = widget.workspace.issues.repo.value;
  var _repos = <String>[];
  String? _failure;
  var _busy = false;

  @override
  void initState() {
    super.initState();
    _readRepos();
  }

  Future<void> _readRepos() async {
    try {
      final settings = await widget.workspace.backend.github.settings();
      if (!mounted) return;
      setState(() {
        _repos = settings.repos;
        _repo ??= settings.repos.firstOrNull;
        if (settings.repos.isEmpty) {
          _failure = 'Choose a repository in Settings → Advanced first.';
        }
      });
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    }
  }

  @override
  void dispose() {
    _title.dispose();
    _body.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    final repo = _repo;
    final title = _title.text.trim();
    if (repo == null) return;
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
      final issues = widget.workspace.issues;
      if (issues.repo.value == repo) {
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
            const SizedBox(height: Space.xl),
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                LabelButton('Cancel', onPressed: () => Navigator.of(context).pop()),
                const SizedBox(width: Space.sm),
                LabelButton(
                  'Create issue',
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
