// A pull request beside the list (space-repos plan, Phase C; Phase D "GitHub like the web"):
// tabs for the Conversation, Commits, Checks and Files changed, and a header with Edit and
// Close or Reopen. The description and comments come from this device's mirror and read again
// whenever it changes; what merging needs is read live from GitHub, and the writes go straight
// there, so offline they are off and say why while comments still queue.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../core/github_calls.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/pulls_state.dart';
import '../../state/workspace.dart';
import '../kit/choice_strip.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/scroll_away_header.dart';
import '../layout.dart';
import '../settings/settings_parts.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'live_parts.dart';
import 'lock_parts.dart';
import 'pull_conversation.dart';
import 'pull_edit_dialog.dart';
import 'pull_files_tab.dart';
import 'pull_parts.dart';
import 'pull_tabs.dart';
import 'section_parts.dart';

enum _Tab {
  conversation('Conversation'),
  commits('Commits'),
  checks('Checks'),
  files('Files changed');

  const _Tab(this.words);

  final String words;
}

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
  PullLive? _live;
  // Whether GitHub couldn't be reached when last asked, which turns the live buttons off.
  var _offline = false;
  // Why GitHub, though reached, hasn't answered yet; null while it is first asked.
  String? _liveFailure;
  var _tab = _Tab.conversation;
  // The tabs shown so far: each is built when first shown and then kept.
  final _seen = {_Tab.conversation};
  var _acting = false;
  // Counts the live reads: a newer one wins.
  var _liveReads = 0;

  @override
  void initState() {
    super.initState();
    widget.pulls.revision.addListener(_mirrorChanged);
    _refresh();
  }

  @override
  void dispose() {
    widget.pulls.revision.removeListener(_mirrorChanged);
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

  // A failed read keeps the last answer, so a dropped connection doesn't take the diff away.
  // `quiet` leaves a refusal unsaid.
  Future<void> _readLive({bool quiet = false}) async {
    final reading = ++_liveReads;
    try {
      final live = await widget.workspace.backend.github.pullLive(widget.pull);
      if (!mounted || reading != _liveReads) return;
      setState(() {
        _live = live;
        _offline = false;
        _liveFailure = null;
      });
    } on Object catch (error) {
      if (!mounted || reading != _liveReads) return;
      setState(() {
        _offline = isOffline(error);
        _liveFailure = _offline ? null : failureWords(error);
      });
      if (!_offline && !quiet) widget.workspace.notices.error(failureWords(error));
    }
  }

  // Refresh, or a sync in the background, which isn't worth a notice while an answer or why
  // there is none stands.
  void _mirrorChanged() {
    _read();
    _readLive(quiet: _live != null || _liveFailure != null);
  }

  // A live write's answer: the pull request as mirrored now.
  void _changed(PullDetail detail) {
    if (!mounted) return;
    setState(() => _detail = detail);
    widget.pulls.mirrorChanged();
  }

  Future<void> _refresh() => Future.wait([_read(), _readLive()]);

  Future<void> _edit(PullDetail detail) async {
    final saved = await showEditPull(context, widget.workspace, detail, savedLate: _changed);
    if (saved != null) _changed(saved);
  }

  Future<void> _setState(PullDetail detail, String next) async {
    setState(() => _acting = true);
    try {
      final saved = await widget.workspace.backend.github.editPull(
        detail.summary.pull,
        PullEdit(state: next),
      );
      widget.workspace.notices.say(
        next == 'closed'
            ? 'Closed ${issueNumber(widget.pull)}.'
            : 'Reopened ${issueNumber(widget.pull)}.',
      );
      _changed(saved);
    } on Object catch (error) {
      widget.workspace.notices.error(failureWords(error));
      if (isOffline(error) && mounted) setState(() => _offline = true);
    } finally {
      if (mounted) setState(() => _acting = false);
    }
  }

  void _choose(_Tab tab) => setState(() {
    _tab = tab;
    _seen.add(tab);
  });

  @override
  Widget build(BuildContext context) {
    final detail = _detail;
    return DetailShell(
      label: 'Pull request ${issueNumber(widget.pull)}',
      child: ScrollAwayHeader(
        always: isPhone(context),
        header: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(Space.lg, Space.lg, Space.lg, 0),
              child: PanelHeading(
                detail?.summary.title ?? issueNumber(widget.pull),
                onClose: () => widget.pulls.selected.value = null,
              ),
            ),
            if (_failure != null)
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: Space.lg),
                child: FailureLine(_failure!),
              ),
            if (detail == null && _failure == null)
              const Padding(
                padding: EdgeInsets.all(Space.lg),
                child: Skeleton(label: 'Reading the pull request', rows: 4),
              ),
            if (detail != null)
              _Header(
                workspace: widget.workspace,
                detail: detail,
                offline: _offline,
                acting: _acting,
                onEdit: () => _edit(detail),
                onState: (next) => _setState(detail, next),
                onRefresh: _refresh,
              ),
          ],
        ),
        body: detail == null ? const SizedBox.shrink() : _tabs(detail),
      ),
    );
  }

  // The tabs' strip stays over them as the header scrolls away.
  Widget _tabs(PullDetail detail) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(Space.lg, Space.md, Space.lg, Space.sm),
        child: Align(
          alignment: Alignment.centerLeft,
          child: ChoiceStrip<_Tab>(
            label: 'Pull request sections',
            values: _Tab.values,
            nameOf: (tab) => tab.words,
            chosen: _tab,
            onChosen: _choose,
            scrolls: true,
          ),
        ),
      ),
      Expanded(
        child: IndexedStack(
          index: _tab.index,
          sizing: StackFit.expand,
          children: [
            for (final tab in _Tab.values)
              _seen.contains(tab) ? _body(tab, detail) : const SizedBox.shrink(),
          ],
        ),
      ),
    ],
  );

  Widget _body(_Tab tab, PullDetail detail) => switch (tab) {
    _Tab.conversation => PullConversation(
      workspace: widget.workspace,
      pulls: widget.pulls,
      detail: detail,
      live: _live,
      liveFailure: _liveFailure,
      offline: _offline,
      onMerged: _changed,
      onRefresh: _refresh,
    ),
    _Tab.commits => PullCommitsTab(workspace: widget.workspace, pull: widget.pull),
    _Tab.checks => PullChecksTab(
      workspace: widget.workspace,
      section: widget.pulls.section,
      pull: widget.pull,
    ),
    _Tab.files => _filesBody(),
  };

  // The changed files need the head the live read names.
  Widget _filesBody() {
    final live = _live;
    if (live != null) {
      return PullFilesTab(workspace: widget.workspace, pull: widget.pull, headSha: live.headSha);
    }
    final failure = _liveFailure;
    return Padding(
      padding: const EdgeInsets.all(Space.lg),
      child: _offline || failure != null
          ? Align(
              alignment: Alignment.topLeft,
              child: failure == null
                  ? NeedsConnectionNote(onRetry: _refresh)
                  : BesideRetry(
                      FailureLine('Couldn’t read the changed files. $failure'),
                      onRetry: _refresh,
                    ),
            )
          : const Skeleton(label: 'Reading the changed files', rows: 3),
    );
  }
}

// What the pull request is and the actions on it: Edit, and Close or Reopen.
class _Header extends StatelessWidget {
  const _Header({
    required this.workspace,
    required this.detail,
    required this.offline,
    required this.acting,
    required this.onEdit,
    required this.onState,
    required this.onRefresh,
  });

  final Workspace workspace;
  final PullDetail detail;
  final bool offline;
  final bool acting;
  final VoidCallback onEdit;
  final ValueChanged<String> onState;
  final Future<void> Function() onRefresh;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final summary = detail.summary;
    final meta = TextStyle(fontSize: Font.small, color: palette.muted);
    return AnimatedSwitcher(
      duration: Motion.switchFor(context),
      child: Padding(
        key: ValueKey(summary.state),
        padding: const EdgeInsets.symmetric(horizontal: Space.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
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
            const SizedBox(height: Space.md),
            WhenEditable(
              workspace: workspace,
              repo: issueRepo(summary.pull),
              builder: (context, editable) => Wrap(
                spacing: Space.sm,
                runSpacing: Space.sm,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  LiveButton(
                    'Edit',
                    offline: offline,
                    readOnly: !editable,
                    onPressed: acting ? null : onEdit,
                  ),
                  if (summary.state != 'merged')
                    LiveButton(
                      summary.state == 'open' ? 'Close pull request' : 'Reopen pull request',
                      offline: offline,
                      readOnly: !editable,
                      busy: acting,
                      onPressed: () => onState(summary.state == 'open' ? 'closed' : 'open'),
                    ),
                  if (offline) NeedsConnectionNote(onRetry: onRefresh),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
