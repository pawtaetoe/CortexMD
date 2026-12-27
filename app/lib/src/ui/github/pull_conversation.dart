// A pull request's Conversation tab: its description, checks, comments, a box to comment in
// that queues until the next sync, and at the end the Merge box.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../core/github_calls.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/pulls_state.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/tokens.dart';
import 'github_words.dart';
import 'issue_detail.dart' show QueuedChanges;
import 'issue_parts.dart';
import 'merge_box.dart';
import 'pull_parts.dart';

class PullConversation extends StatefulWidget {
  const PullConversation({
    super.key,
    required this.workspace,
    required this.pulls,
    required this.detail,
    required this.live,
    required this.liveFailure,
    required this.offline,
    required this.onMerged,
    required this.onRefresh,
  });

  final Workspace workspace;
  final PullsState pulls;
  final PullDetail detail;
  final PullLive? live;
  final String? liveFailure;
  final bool offline;
  final ValueChanged<PullDetail> onMerged;
  final Future<void> Function() onRefresh;

  @override
  State<PullConversation> createState() => _PullConversationState();
}

class _PullConversationState extends State<PullConversation> {
  final _comment = TextEditingController();
  var _busy = false;

  @override
  void dispose() {
    _comment.dispose();
    super.dispose();
  }

  Future<void> _sendComment() async {
    final body = _comment.text.trim();
    if (body.isEmpty) return;
    setState(() => _busy = true);
    try {
      await widget.workspace.backend.github.commentOnPull(widget.detail.summary.pull, body);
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
    final palette = Palette.of(context);
    final detail = widget.detail;
    final summary = detail.summary;
    final words = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text);
    return ListView(
      padding: const EdgeInsets.all(Space.lg),
      children: [
        if (detail.changes.isNotEmpty) ...[
          QueuedChanges(
            workspace: widget.workspace,
            onChanged: widget.pulls.mirrorChanged,
            changes: detail.changes,
          ),
          const SizedBox(height: Space.md),
        ],
        SelectableText(detail.body.isEmpty ? 'No description.' : detail.body, style: words),
        const SizedBox(height: Space.lg),
        _Checks(pull: summary),
        const SizedBox(height: Space.lg),
        for (final comment in detail.comments) CommentTile(comment),
        CommentComposer(
          workspace: widget.workspace,
          repo: issueRepo(summary.pull),
          controller: _comment,
          busy: _busy,
          onSend: _sendComment,
        ),
        const SizedBox(height: Space.lg),
        MergeBox(
          workspace: widget.workspace,
          pull: summary,
          live: widget.live,
          liveFailure: widget.liveFailure,
          offline: widget.offline,
          onMerged: widget.onMerged,
          onRefresh: widget.onRefresh,
        ),
        const SizedBox(height: Space.md),
        Align(
          alignment: Alignment.centerLeft,
          child: LabelButton(
            'Open on GitHub',
            onPressed: () => widget.workspace.openOnGitHub(pullUrl(summary.pull)),
          ),
        ),
      ],
    );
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
