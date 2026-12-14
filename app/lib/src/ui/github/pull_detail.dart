// A pull request beside the list (space-repos plan, Phase C): its description, checks and
// comments, and a box to comment in that queues until the next sync. Merging, approving and
// requesting changes stay on github.com, which the page says and offers. Read again whenever
// the mirror changes.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../core/github_calls.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/pulls_state.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../popup.dart';
import '../settings/settings_parts.dart';
import '../skeleton.dart';
import '../tokens.dart';
import 'github_words.dart';
import 'issue_detail.dart' show QueuedChanges;
import 'issue_parts.dart';
import 'pull_parts.dart';
import 'section_parts.dart';

class PullDetailPane extends StatefulWidget {
  const PullDetailPane({
    super.key,
    required this.workspace,
    required this.pulls,
    required this.pull,
  });

  final Workspace workspace;
  // The section's Pull requests the pull request is open in.
  final PullsState pulls;
  final String pull;

  @override
  State<PullDetailPane> createState() => _PullDetailPaneState();
}

class _PullDetailPaneState extends State<PullDetailPane> {
  PullDetail? _detail;
  String? _failure;
  var _busy = false;
  final _comment = TextEditingController();

  @override
  void initState() {
    super.initState();
    widget.pulls.revision.addListener(_read);
    _read();
  }

  @override
  void dispose() {
    widget.pulls.revision.removeListener(_read);
    _comment.dispose();
    super.dispose();
  }

  Future<void> _read() async {
    try {
      final detail = await widget.workspace.backend.github.pull(widget.pull);
      if (!mounted) return;
      setState(() {
        _detail = detail;
        _failure = null;
      });
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    }
  }

  Future<void> _sendComment() async {
    final body = _comment.text.trim();
    if (body.isEmpty) return;
    setState(() => _busy = true);
    try {
      await widget.workspace.backend.github.commentOnPull(widget.pull, body);
      _comment.clear();
      widget.workspace.notices.say('Comment queued. It reaches GitHub the next time it syncs.');
      widget.pulls.mirrorChanged();
    } on Object catch (error) {
      widget.workspace.notices.error(failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final detail = _detail;
    return DetailPanel(
      label: 'Pull request ${issueNumber(widget.pull)}',
      children: [
        PanelHeading(
          detail?.summary.title ?? issueNumber(widget.pull),
          onClose: () => widget.pulls.selected.value = null,
        ),
        if (_failure != null) FailureLine(_failure!),
        if (detail == null && _failure == null)
          const Padding(
            padding: EdgeInsets.only(top: Space.md),
            child: Skeleton(label: 'Reading the pull request', rows: 4),
          ),
        if (detail != null) ..._shown(context, detail),
      ],
    );
  }

  List<Widget> _shown(BuildContext context, PullDetail detail) {
    final palette = Palette.of(context);
    final summary = detail.summary;
    final meta = TextStyle(fontSize: Font.small, color: palette.muted);
    final words = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text);
    return [
      const SizedBox(height: Space.xs),
      Row(
        children: [
          PullStateIcon(state: summary.state),
          const SizedBox(width: Space.xs),
          Expanded(
            child: Text(
              '${issueNumber(summary.pull)}, ${summary.state}'
              '${summary.author == null ? '' : ', opened by ${summary.author}'}',
              style: meta,
            ),
          ),
        ],
      ),
      const SizedBox(height: Space.xs),
      Text('${summary.head} into ${summary.base}', style: meta),
      if (detail.changes.isNotEmpty) ...[
        const SizedBox(height: Space.md),
        QueuedChanges(
          workspace: widget.workspace,
          onChanged: widget.pulls.mirrorChanged,
          changes: detail.changes,
        ),
      ],
      const SizedBox(height: Space.md),
      SelectableText(detail.body.isEmpty ? 'No description.' : detail.body, style: words),
      const SizedBox(height: Space.lg),
      _Checks(pull: summary),
      const SizedBox(height: Space.lg),
      _GitHubNote(workspace: widget.workspace, pull: summary.pull),
      const SizedBox(height: Space.lg),
      for (final comment in detail.comments) CommentTile(comment),
      CommentComposer(controller: _comment, busy: _busy, onSend: _sendComment),
    ];
  }
}

// Where the checks and the review stand, in a sentence beside the pills.
class _Checks extends StatelessWidget {
  const _Checks({required this.pull});

  final PullSummary pull;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final said = switch (pull.checks) {
      'success' => 'Every check passed.',
      'failure' => 'A check failed.',
      'pending' => 'Checks are still running.',
      _ => 'No checks have run.',
    };
    final chips = pullChips(pull);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          'Checks',
          style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text),
        ),
        const SizedBox(height: Space.xs),
        Text(
          said,
          style: TextStyle(fontSize: Font.ui, color: palette.text),
        ),
        if (chips.isNotEmpty) ...[
          const SizedBox(height: Space.sm),
          Wrap(spacing: Space.xs, runSpacing: Space.xs, children: chips),
        ],
      ],
    );
  }
}

// Merging and reviewing aren't done here, so say where they are.
class _GitHubNote extends StatelessWidget {
  const _GitHubNote({required this.workspace, required this.pull});

  final Workspace workspace;
  final String pull;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Icon(Icons.info_outline, size: 16, color: palette.muted),
            const SizedBox(width: Space.xs),
            Expanded(
              child: Text(
                'Merging, approving and requesting changes happen on github.com.',
                style: TextStyle(fontSize: Font.ui, height: 1.45, color: palette.muted),
              ),
            ),
          ],
        ),
        const SizedBox(height: Space.sm),
        LabelButton('Open on GitHub', onPressed: () => workspace.openOnGitHub(pullUrl(pull))),
      ],
    );
  }
}
