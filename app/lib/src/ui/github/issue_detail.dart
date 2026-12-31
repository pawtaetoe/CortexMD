// An issue beside the listing (docs/04 §3): its body, status on the project board,
// sub-issues and comments, its edits waiting to send with any conflict to settle, and Close,
// Comment and Create linked page. Read again whenever the mirror changes.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../core/github_calls.dart';
import '../../rust/api/github.dart';
import '../../state/issues_state.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../settings/settings_parts.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'issue_parts.dart';
import 'issue_pickers.dart';
import 'issue_title.dart';
import 'lock_parts.dart';
import 'section_parts.dart';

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

  String get _repo => issueRepo(widget.issue);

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
  // The notice offers Undo when `undo` is given.
  Future<void> _write(
    Future<Object?> Function() write,
    String done, {
    Future<void> Function()? undo,
  }) async {
    setState(() => _busy = true);
    try {
      await write();
      widget.workspace.notices.say(done, actionLabel: undo == null ? null : 'Undo', action: undo);
      widget.issues.mirrorChanged();
    } on Object catch (error) {
      widget.workspace.notices.error(failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  static const _syncs = 'It reaches GitHub the next time it syncs.';

  // Closing needs no question: its notice has Undo, which reopens.
  void _setState(IssueDetail detail, String state) => _write(
    () => _github.editIssue(widget.issue, IssueEdit(state: state), detail.summary.updatedAt),
    state == 'closed'
        ? 'Closing ${issueNumber(widget.issue)}. $_syncs'
        : 'Reopening ${issueNumber(widget.issue)}. $_syncs',
    undo: state == 'closed' ? _reopen : null,
  );

  // Undo of Close. The repository may have gone read only since, which it must respect.
  Future<void> _reopen() async {
    final notices = widget.workspace.notices;
    final number = issueNumber(widget.issue);
    if (!widget.workspace.repoLocks.editable(_repo)) {
      notices.error('Couldn’t reopen $number. $_repo is read only again. Unlock it to reopen.');
      return;
    }
    try {
      final detail = await _github.issue(widget.issue);
      await _github.editIssue(widget.issue, IssueEdit(state: 'open'), detail.summary.updatedAt);
      notices.say('Reopening $number. $_syncs');
      widget.issues.mirrorChanged();
    } on Object catch (error) {
      notices.error(failureWords(error));
    }
  }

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
    final detail = _detail;
    return DetailPanel(
      label: 'Issue ${issueNumber(widget.issue)}',
      children: [
        PanelHeading(
          detail?.summary.title ?? issueNumber(widget.issue),
          onClose: () => widget.issues.selected.value = null,
          editable: detail == null
              ? null
              : WhenEditable(
                  workspace: widget.workspace,
                  repo: _repo,
                  builder: (context, editable) => IssueTitle(
                    title: detail.summary.title,
                    editable: editable,
                    onSave: (title) => _rename(detail, title),
                    onRefused: () => widget.workspace.notices.error(
                      'A title can’t be empty, so the old one stays.',
                    ),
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
          Flexible(
            child: Text(
              '${issueNumber(summary.issue)}, ${summary.state == 'open' ? 'open' : 'closed'}'
              '${detail.author == null ? '' : ', opened by ${detail.author}'}',
              style: meta,
            ),
          ),
        ],
      ),
      if (detail.changes.isNotEmpty) ...[
        const SizedBox(height: Space.md),
        QueuedChanges(
          workspace: widget.workspace,
          onChanged: widget.issues.mirrorChanged,
          changes: detail.changes,
        ),
      ],
      const SizedBox(height: Space.md),
      WhenEditable(
        workspace: widget.workspace,
        repo: _repo,
        builder: (context, editable) => IssueFieldRow(
          name: 'Labels',
          spoken: summary.labels.isEmpty ? 'none' : summary.labels.join(', '),
          editable: editable,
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
      ),
      WhenEditable(
        workspace: widget.workspace,
        repo: _repo,
        builder: (context, editable) => IssueFieldRow(
          name: 'Assigned to',
          spoken: summary.assignees.isEmpty ? 'no one' : summary.assignees.join(', '),
          editable: editable,
          onPressed: () => _editAssignees(detail),
          child: Text(
            summary.assignees.isEmpty
                ? 'No one'
                : summary.assignees.map((each) => '@$each').join(', '),
            style: TextStyle(fontSize: Font.ui, color: palette.text),
          ),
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
          LockedButton(
            summary.state == 'open' ? 'Close issue' : 'Reopen issue',
            workspace: widget.workspace,
            repo: _repo,
            busy: _busy,
            onPressed: () => _setState(detail, summary.state == 'open' ? 'closed' : 'open'),
          ),
          LabelButton('Create linked page', busy: _busy, onPressed: _linkedPage),
        ],
      ),
      const SizedBox(height: Space.lg),
      for (final comment in detail.comments) CommentTile(comment),
      CommentComposer(
        workspace: widget.workspace,
        repo: _repo,
        controller: _comment,
        busy: _busy,
        onSend: _sendComment,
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
  Widget build(BuildContext context) =>
      WhenEditable(workspace: workspace, repo: issueRepo(issue), builder: _row);

  Widget _row(BuildContext context, bool editable) {
    final palette = Palette.of(context);
    final project = issues.projects.value.where((each) => each.id == status.projectId).firstOrNull;
    final movable = editable && project != null && project.canUpdate;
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
                      if (movable) Icon(AppIcons.dropdown, size: 16, color: palette.muted),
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
    required this.onChanged,
    required this.changes,
  });

  final Workspace workspace;
  // Reads what changed again, once a conflict is settled.
  final VoidCallback onChanged;
  final List<QueuedChange> changes;

  Future<void> _settle(QueuedChange change, {required bool mine}) async {
    try {
      await workspace.backend.github.resolve(change.opId, mine: mine);
      workspace.notices.say(mine ? 'Your edit will be sent again.' : 'Kept GitHub’s version.');
      onChanged();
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
                    Icon(AppIcons.error, size: 16, color: palette.error),
                    const SizedBox(width: Space.xs),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            'A change couldn’t be sent. ${change.error ?? ''}'.trim(),
                            style: words.copyWith(color: palette.error),
                          ),
                          // Selectable, so refused writing can be copied back.
                          if (change.text case final text?) SelectableText(text, style: words),
                        ],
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
