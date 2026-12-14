// An issue beside the listing (docs/04 §3): its body, status on the project board,
// sub-issues and comments, its edits waiting to send with any conflict to settle, and Close,
// Comment and Create linked page. Read again whenever the mirror changes.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../core/github_calls.dart';
import '../../rust/api/github.dart';
import '../../state/issues_state.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../layout.dart';
import '../popup.dart';
import '../pressable.dart';
import '../settings/settings_parts.dart';
import '../skeleton.dart';
import '../tokens.dart';
import 'issue_parts.dart';
import 'issue_pickers.dart';
import 'issue_title.dart';

class IssueDetailPane extends StatefulWidget {
  const IssueDetailPane({
    super.key,
    required this.workspace,
    required this.issues,
    required this.issue,
  });

  final Workspace workspace;
  // The section's Issues the issue is open in.
  final IssuesState issues;
  final String issue;

  @override
  State<IssueDetailPane> createState() => _IssueDetailPaneState();
}

class _IssueDetailPaneState extends State<IssueDetailPane> {
  IssueDetail? _detail;
  String? _failure;
  var _busy = false;
  final _comment = TextEditingController();

  GitHubCalls get _github => widget.workspace.backend.github;

  @override
  void initState() {
    super.initState();
    widget.issues.revision.addListener(_read);
    _read();
  }

  @override
  void dispose() {
    widget.issues.revision.removeListener(_read);
    _comment.dispose();
    super.dispose();
  }

  Future<void> _read() async {
    try {
      final detail = await _github.issue(widget.issue);
      if (!mounted) return;
      setState(() {
        _detail = detail;
        _failure = null;
      });
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    }
  }

  // Runs a queued write, then reads the issue and the listing again.
  Future<void> _write(Future<Object?> Function() write, String done) async {
    setState(() => _busy = true);
    try {
      await write();
      widget.workspace.notices.say(done);
      widget.issues.mirrorChanged();
    } on Object catch (error) {
      widget.workspace.notices.error(failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _setState(IssueDetail detail, String state) => _write(
    () => _github.editIssue(widget.issue, IssueEdit(state: state), detail.summary.updatedAt),
    state == 'closed'
        ? 'Closing ${issueNumber(widget.issue)}. It reaches GitHub the next time it syncs.'
        : 'Reopening ${issueNumber(widget.issue)}. It reaches GitHub the next time it syncs.',
  );

  static const _syncs = 'It reaches GitHub the next time it syncs.';

  void _rename(IssueDetail detail, String title) => _write(
    () => _github.editIssue(widget.issue, IssueEdit(title: title), detail.summary.updatedAt),
    'Renaming ${issueNumber(widget.issue)}. $_syncs',
  );

  Future<void> _editLabels(IssueDetail detail) async {
    final current = detail.summary.labels;
    final picked = await pickLabels(
      context,
      labels: () => _github.labels(issueRepo(widget.issue)),
      current: current,
    );
    if (picked == null || !mounted || _sameNames(picked, current)) return;
    await _write(
      () => _github.editIssue(
        widget.issue,
        IssueEdit(labels: picked),
        (_detail ?? detail).summary.updatedAt,
      ),
      'Changing the labels on ${issueNumber(widget.issue)}. $_syncs',
    );
  }

  Future<void> _editAssignees(IssueDetail detail) async {
    final current = detail.summary.assignees;
    final repo = issueRepo(widget.issue);
    final picked = await pickAssignees(
      context,
      peers: () => widget.workspace.backend.people.peers().then((list) => list.peers),
      seen: () => _github.assignees(repo),
      current: current,
    );
    if (picked == null || !mounted || _sameNames(picked, current)) return;
    await _write(
      () => _github.editIssue(
        widget.issue,
        IssueEdit(assignees: picked),
        (_detail ?? detail).summary.updatedAt,
      ),
      'Changing who ${issueNumber(widget.issue)} is assigned to. $_syncs',
    );
  }

  // The same names, in any order, ignoring case as GitHub does.
  bool _sameNames(List<String> a, List<String> b) {
    final left = _lowered(a);
    final right = _lowered(b);
    return left.length == right.length && left.containsAll(right);
  }

  Set<String> _lowered(List<String> names) => {for (final name in names) name.toLowerCase()};

  void _sendComment() {
    final body = _comment.text.trim();
    if (body.isEmpty) return;
    _write(() async {
      await _github.comment(widget.issue, body);
      _comment.clear();
      return null;
    }, 'Comment queued. It reaches GitHub the next time it syncs.');
  }

  Future<void> _linkedPage() async {
    setState(() => _busy = true);
    try {
      final note = await _github.issueNote(widget.issue);
      await widget.workspace.refreshTrees();
      await widget.workspace.openPage(note.path, note.title);
    } on Object catch (error) {
      widget.workspace.notices.error('Couldn’t make the page. ${failureWords(error)}');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final detail = _detail;
    final phone = isPhone(context);
    return Container(
      // A phone's pane takes the listing's place, at its full width.
      width: phone ? null : 420,
      margin: EdgeInsets.only(left: phone ? 0 : Space.md, bottom: Space.lg),
      decoration: BoxDecoration(
        color: palette.raised,
        borderRadius: BorderRadius.circular(Space.radius + 2),
        border: Border.all(color: palette.border),
      ),
      child: Semantics(
        container: true,
        label: 'Issue ${issueNumber(widget.issue)}',
        child: ListView(
          padding: const EdgeInsets.all(Space.lg),
          children: [
            PanelHeading(
              detail?.summary.title ?? issueNumber(widget.issue),
              onClose: () => widget.issues.selected.value = null,
              editable: detail == null
                  ? null
                  : IssueTitle(
                      title: detail.summary.title,
                      onSave: (title) => _rename(detail, title),
                      onRefused: () => widget.workspace.notices.error(
                        'A title can’t be empty, so the old one stays.',
                      ),
                    ),
            ),
            if (_failure != null) FailureLine(_failure!),
            if (detail == null && _failure == null)
              const Padding(
                padding: EdgeInsets.only(top: Space.md),
                child: Skeleton(label: 'Reading the issue', rows: 4),
              ),
            if (detail != null) ..._shown(context, detail),
          ],
        ),
      ),
    );
  }

  List<Widget> _shown(BuildContext context, IssueDetail detail) {
    final palette = Palette.of(context);
    final summary = detail.summary;
    final meta = TextStyle(fontSize: Font.small, color: palette.muted);
    return [
      const SizedBox(height: Space.xs),
      Row(
        children: [
          IssueStateIcon(state: summary.state),
          const SizedBox(width: Space.xs),
          Text(
            '${issueNumber(summary.issue)}, ${summary.state == 'open' ? 'open' : 'closed'}'
            '${detail.author == null ? '' : ', opened by ${detail.author}'}',
            style: meta,
          ),
        ],
      ),
      if (detail.changes.isNotEmpty) ...[
        const SizedBox(height: Space.md),
        QueuedChanges(workspace: widget.workspace, issues: widget.issues, changes: detail.changes),
      ],
      const SizedBox(height: Space.md),
      IssueFieldRow(
        name: 'Labels',
        spoken: summary.labels.isEmpty ? 'none' : summary.labels.join(', '),
        onPressed: () => _editLabels(detail),
        child: summary.labels.isEmpty
            ? Text(
                'None',
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              )
            : Wrap(
                spacing: Space.xs,
                runSpacing: Space.xs,
                children: [for (final label in summary.labels) LabelPill(label)],
              ),
      ),
      IssueFieldRow(
        name: 'Assigned to',
        spoken: summary.assignees.isEmpty ? 'no one' : summary.assignees.join(', '),
        onPressed: () => _editAssignees(detail),
        child: Text(
          summary.assignees.isEmpty
              ? 'No one'
              : summary.assignees.map((each) => '@$each').join(', '),
          style: TextStyle(fontSize: Font.ui, color: palette.text),
        ),
      ),
      for (final status in detail.statuses) ...[
        const SizedBox(height: Space.sm),
        _StatusRow(
          workspace: widget.workspace,
          issues: widget.issues,
          issue: widget.issue,
          status: status,
        ),
      ],
      const SizedBox(height: Space.md),
      SelectableText(
        detail.body.isEmpty ? 'No description.' : detail.body,
        style: TextStyle(fontSize: Font.ui, height: 1.55, color: palette.text),
      ),
      if (detail.subIssues.isNotEmpty) ...[
        const SizedBox(height: Space.lg),
        Text(
          'Sub-issues',
          style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text),
        ),
        for (final sub in detail.subIssues)
          Padding(
            padding: const EdgeInsets.only(top: Space.xs),
            child: Row(
              children: [
                IssueStateIcon(state: sub.state),
                const SizedBox(width: Space.xs),
                Expanded(
                  child: Text(
                    sub.title,
                    style: TextStyle(fontSize: Font.ui, color: palette.text),
                  ),
                ),
              ],
            ),
          ),
      ],
      const SizedBox(height: Space.lg),
      Wrap(
        spacing: Space.sm,
        runSpacing: Space.sm,
        children: [
          LabelButton(
            summary.state == 'open' ? 'Close issue' : 'Reopen issue',
            busy: _busy,
            onPressed: () => _setState(detail, summary.state == 'open' ? 'closed' : 'open'),
          ),
          LabelButton('Create linked page', busy: _busy, onPressed: _linkedPage),
        ],
      ),
      const SizedBox(height: Space.lg),
      for (final comment in detail.comments)
        Container(
          margin: const EdgeInsets.only(bottom: Space.sm),
          padding: const EdgeInsets.all(Space.md),
          decoration: BoxDecoration(
            color: palette.codeFill,
            borderRadius: BorderRadius.circular(Space.radius),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                '${comment.author ?? 'Someone'}${comment.pending ? ', waiting to send' : ''}',
                style: meta.copyWith(fontWeight: FontWeight.w600),
              ),
              const SizedBox(height: Space.xs),
              SelectableText(
                comment.body,
                style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text),
              ),
            ],
          ),
        ),
      SettingsField(
        controller: _comment,
        label: 'Comment',
        hint: 'Write a comment',
        onSubmitted: (_) => _sendComment(),
      ),
      const SizedBox(height: Space.sm),
      Align(
        alignment: Alignment.centerLeft,
        child: LabelButton(
          'Comment',
          tone: ButtonTone.primary,
          busy: _busy,
          onPressed: _sendComment,
        ),
      ),
    ];
  }
}

// The issue's place on a project board, moved from a menu of its Status options.
class _StatusRow extends StatelessWidget {
  const _StatusRow({
    required this.workspace,
    required this.issues,
    required this.issue,
    required this.status,
  });

  final Workspace workspace;
  final IssuesState issues;
  final String issue;
  final IssueStatusIn status;

  Future<void> _move(String? to) async {
    try {
      await workspace.backend.github.setStatus(issue, status.projectId, to);
      workspace.notices.say(
        'Moving to ${to ?? 'no status'}. It reaches GitHub the next time it syncs.',
      );
      issues.mirrorChanged();
    } on Object catch (error) {
      workspace.notices.error(failureWords(error));
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final project = issues.projects.value.where((each) => each.id == status.projectId).firstOrNull;
    final movable = project != null && project.canUpdate;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Flexible(
              child: Text(
                '${status.project}: ',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui, color: palette.muted),
              ),
            ),
            Flexible(
              child: Builder(
                builder: (context) => Pressable(
                  label: 'Status: ${status.status}',
                  onPressed: !movable
                      ? null
                      : () => showMenuFrom(context, [
                          for (final option in project.statusOptions)
                            MenuEntry(
                              option,
                              () => _move(option),
                              checked: option == status.status,
                            ),
                          null,
                          MenuEntry('No status', () => _move(null)),
                        ]),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Flexible(
                        child: Text(
                          status.status,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(fontSize: Font.ui, color: palette.text),
                        ),
                      ),
                      if (movable) Icon(Icons.expand_more, size: 16, color: palette.muted),
                    ],
                  ),
                ),
              ),
            ),
          ],
        ),
        if (project != null && !project.canUpdate)
          Padding(
            padding: const EdgeInsets.only(top: Space.xxs),
            child: Text(
              'You can see this project but not change it.',
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
          ),
      ],
    );
  }
}

// An issue's fields as people say them, for a conflict's "GitHub changed the …".
const _fieldWords = {'body': 'description', 'state': 'status', 'issue_type': 'type'};

String _fieldName(String field) => _fieldWords[field] ?? field;

// An issue's edits not yet on GitHub: how many wait, those that failed and why, and
// conflicts to settle with Send my edit or Keep GitHub’s.
class QueuedChanges extends StatelessWidget {
  const QueuedChanges({
    super.key,
    required this.workspace,
    required this.issues,
    required this.changes,
  });

  final Workspace workspace;
  final IssuesState issues;
  final List<QueuedChange> changes;

  Future<void> _settle(QueuedChange change, {required bool mine}) async {
    try {
      await workspace.backend.github.resolve(change.opId, mine: mine);
      workspace.notices.say(mine ? 'Your edit will be sent again.' : 'Kept GitHub’s version.');
      issues.mirrorChanged();
    } on Object catch (error) {
      workspace.notices.error(failureWords(error));
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final waiting = changes.where((change) => change.status == 'pending').length;
    final words = TextStyle(fontSize: Font.ui, height: 1.45, color: palette.text);
    return Container(
      padding: const EdgeInsets.all(Space.md),
      decoration: BoxDecoration(
        color: palette.codeFill,
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Semantics(
        liveRegion: true,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (waiting > 0)
              Text(
                waiting == 1
                    ? '1 change is waiting to send to GitHub.'
                    : '$waiting changes are waiting to send to GitHub.',
                style: words,
              ),
            for (final change in changes.where((change) => change.status == 'failed'))
              Padding(
                padding: const EdgeInsets.only(top: Space.xs),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Icon(Icons.error_outline, size: 16, color: palette.error),
                    const SizedBox(width: Space.xs),
                    Expanded(
                      child: Text(
                        'A change couldn’t be sent. ${change.error ?? ''}'.trim(),
                        style: words.copyWith(color: palette.error),
                      ),
                    ),
                  ],
                ),
              ),
            for (final change in changes.where((change) => change.status == 'conflict')) ...[
              for (final conflict in change.conflicts)
                Padding(
                  padding: const EdgeInsets.only(top: Space.xs),
                  child: Text(
                    'GitHub changed the ${_fieldName(conflict.field)} while your edit waited. Yours: '
                    '${conflict.mine}. GitHub’s: ${conflict.theirs}.',
                    style: words,
                  ),
                ),
              const SizedBox(height: Space.sm),
              Wrap(
                spacing: Space.sm,
                runSpacing: Space.xs,
                children: [
                  LabelButton('Send my edit', onPressed: () => _settle(change, mine: true)),
                  LabelButton('Keep GitHub’s', onPressed: () => _settle(change, mine: false)),
                ],
              ),
            ],
          ],
        ),
      ),
    );
  }
}
