// The Merge box at the end of a pull request's Conversation (Phase D), as on github.com: the
// methods the repository allows (the last one used here first), the title and message each
// method prefills, a switch to delete the branch after, and the reason when it can't merge.
// After a merge it offers Delete branch, with Restore. Live: offline the buttons are off.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../core/github_calls.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../kit/motion.dart';
import '../settings/settings_parts.dart';
import '../kit/app_switch.dart';
import '../kit/tokens.dart';
import 'branch_actions.dart';
import 'live_parts.dart';
import 'lock_parts.dart';

const _lastMethodKey = 'github.mergeMethod';

String _methodName(String method) => switch (method) {
  'squash' => 'Squash',
  'rebase' => 'Rebase',
  _ => 'Merge commit',
};

String _mergeWords(String method) => switch (method) {
  'squash' => 'Squash and merge',
  'rebase' => 'Rebase and merge',
  _ => 'Merge pull request',
};

class MergeBox extends StatefulWidget {
  const MergeBox({
    super.key,
    required this.workspace,
    required this.pull,
    required this.live,
    required this.liveFailure,
    required this.offline,
    required this.onMerged,
    required this.onRefresh,
  });

  final Workspace workspace;
  final PullSummary pull;
  // What GitHub says about merging it now; null while that is being read, or when it couldn't
  // be, which `liveFailure` or `offline` then says.
  final PullLive? live;
  final String? liveFailure;
  final bool offline;
  // Hears the pull request as it is after a merge.
  final ValueChanged<PullDetail> onMerged;
  // Reads the pull request and what GitHub says about it again.
  final Future<void> Function() onRefresh;

  @override
  State<MergeBox> createState() => _MergeBoxState();
}

class _MergeBoxState extends State<MergeBox> {
  final _title = TextEditingController();
  final _message = TextEditingController();
  // What the app last put in the two fields, to tell it from what the user wrote.
  var _filledTitle = '';
  var _filledMessage = '';
  String? _method;
  var _delete = false;
  var _busy = false;
  // Whether the head branch was deleted from here, so Delete branch gives way to nothing.
  var _branchGone = false;
  String? _failure;

  @override
  void initState() {
    super.initState();
    _settle();
  }

  @override
  void didUpdateWidget(MergeBox old) {
    super.didUpdateWidget(old);
    final (was, now) = (old.live, widget.live);
    // A new head, or the first read, starts the method and the app's own words again.
    if (now != null && (was == null || was.headSha != now.headSha)) _settle();
  }

  @override
  void dispose() {
    _title.dispose();
    _message.dispose();
    super.dispose();
  }

  // The method: the last used on this device when the repository still allows it.
  void _settle() {
    final methods = widget.live?.mergeMethods ?? const [];
    if (methods.isEmpty) return;
    final kept = widget.workspace.backend.device.read(_lastMethodKey);
    _method = methods.contains(kept) ? kept as String : methods.first;
    _fill();
  }

  // The title and message GitHub would prefill for the method; rebase takes neither. A field
  // the user changed is left alone.
  void _fill() {
    final live = widget.live;
    if (live == null) return;
    final (title, message) = switch (_method) {
      'squash' => (live.squashTitle, live.squashMessage),
      'rebase' => ('', ''),
      _ => (live.mergeTitle, live.mergeMessage),
    };
    if (_title.text == _filledTitle) _title.text = _filledTitle = title;
    if (_message.text == _filledMessage) _message.text = _filledMessage = message;
  }

  void _choose(String method) {
    widget.workspace.backend.device.write(_lastMethodKey, method);
    setState(() => _method = method);
    _fill();
  }

  Future<void> _merge() async {
    final (live, method) = (widget.live, _method);
    if (live == null || method == null) return;
    setState(() {
      _busy = true;
      _failure = null;
    });
    final workspace = widget.workspace;
    final pull = widget.pull;
    final deleting = _delete && live.canDeleteBranch;
    try {
      final merged = await workspace.backend.github.mergePull(
        pull.pull,
        method,
        live.headSha,
        title: method == 'rebase' ? null : _title.text,
        message: method == 'rebase' ? null : _message.text,
        deleteBranch: deleting,
      );
      workspace.notices.say('Merged ${issueNumber(pull.pull)}.');
      if (deleting && mounted) {
        setState(() => _branchGone = true);
        offerRestore(
          workspace,
          repo: issueRepo(pull.pull),
          name: pull.head,
          sha: live.headSha,
          onChanged: _branchChanged,
        );
      }
      widget.onMerged(merged);
    } on Object catch (error) {
      final words = failureWords(error);
      // The merge went through and only the branch stayed: the pull request has changed.
      if (words.startsWith('Merged, but')) {
        workspace.notices.error(words);
        widget.onRefresh();
      } else if (mounted) {
        setState(() => _failure = words);
        // A moved head or new checks change what can be merged.
        widget.onRefresh();
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _branchChanged(bool gone) {
    if (mounted) setState(() => _branchGone = gone);
    widget.onRefresh();
  }

  Future<void> _deleteBranch() async {
    final pull = widget.pull;
    await deleteBranchWithRestore(
      context,
      widget.workspace,
      repo: issueRepo(pull.pull),
      name: pull.head,
      onChanged: _branchChanged,
    );
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final live = widget.live;
    final state = widget.pull.state;
    final Widget content;
    if (state == 'merged') {
      content = _Merged(
        workspace: widget.workspace,
        repo: issueRepo(widget.pull.pull),
        deletable: live?.canDeleteBranch == true && !_branchGone,
        offline: widget.offline,
        onDelete: _deleteBranch,
        onRefresh: widget.onRefresh,
      );
    } else if (state == 'closed') {
      content = Text(
        'This pull request is closed.',
        style: TextStyle(fontSize: Font.ui, color: palette.muted),
      );
    } else if (live == null) {
      content = widget.offline
          ? NeedsConnectionNote(onRetry: widget.onRefresh)
          : widget.liveFailure != null
          ? BesideRetry(
              FailureLine('Couldn’t read whether it can merge. ${widget.liveFailure}'),
              onRetry: widget.onRefresh,
            )
          : Text(
              'Reading whether it can merge…',
              style: TextStyle(fontSize: Font.ui, color: palette.muted),
            );
    } else {
      content = _form(context, live);
    }
    return Container(
      padding: const EdgeInsets.all(Space.md),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Semantics(
        container: true,
        label: 'Merge',
        child: AnimatedSwitcher(
          duration: Motion.switchFor(context),
          switchInCurve: Motion.curve,
          switchOutCurve: Motion.curve,
          child: KeyedSubtree(key: ValueKey((state, live == null)), child: content),
        ),
      ),
    );
  }

  Widget _form(BuildContext context, PullLive live) {
    final palette = Palette.of(context);
    final methods = live.mergeMethods;
    final method = _method ?? methods.firstOrNull;
    final blocked = live.blocked;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          'Merge',
          style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text),
        ),
        const SizedBox(height: Space.sm),
        if (methods.isEmpty)
          Text(
            'This repository allows no way of merging.',
            style: TextStyle(fontSize: Font.ui, color: palette.muted),
          )
        else ...[
          if (methods.length > 1)
            Align(
              alignment: Alignment.centerLeft,
              child: SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: ChoiceStrip<String>(
                  label: 'Merge method',
                  values: methods,
                  nameOf: _methodName,
                  chosen: method!,
                  onChosen: _choose,
                ),
              ),
            ),
          if (method != 'rebase') ...[
            const SizedBox(height: Space.md),
            SettingsField(controller: _title, label: 'Commit title'),
            const SizedBox(height: Space.md),
            SettingsField(controller: _message, label: 'Commit message', minLines: 3, maxLines: 8),
          ],
          if (live.canDeleteBranch)
            SettingsRow(
              label: 'Delete branch after merging',
              child: AppSwitch(value: _delete, onChanged: (on) => setState(() => _delete = on)),
            ),
        ],
        if (blocked != null) ...[
          const SizedBox(height: Space.sm),
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Icon(AppIcons.info, size: 16, color: palette.muted),
              const SizedBox(width: Space.xs),
              Expanded(
                child: Text(
                  blocked,
                  style: TextStyle(fontSize: Font.ui, height: 1.45, color: palette.text),
                ),
              ),
            ],
          ),
        ],
        if (_failure != null) FailureLine(_failure!),
        const SizedBox(height: Space.md),
        WhenEditable(
          workspace: widget.workspace,
          repo: issueRepo(widget.pull.pull),
          builder: (context, editable) => Wrap(
            spacing: Space.sm,
            runSpacing: Space.sm,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              LiveButton(
                method == null ? 'Merge pull request' : _mergeWords(method),
                tone: ButtonTone.primary,
                busy: _busy,
                offline: widget.offline,
                readOnly: !editable,
                onPressed: blocked != null || method == null ? null : _merge,
              ),
              if (blocked != null && !widget.offline)
                LabelButton('Check again', onPressed: widget.onRefresh),
              if (widget.offline) NeedsConnectionNote(onRetry: widget.onRefresh),
            ],
          ),
        ),
      ],
    );
  }
}

// What the box says once merged, and Delete branch while the branch still can be deleted.
class _Merged extends StatelessWidget {
  const _Merged({
    required this.workspace,
    required this.repo,
    required this.deletable,
    required this.offline,
    required this.onDelete,
    required this.onRefresh,
  });

  final Workspace workspace;
  final String repo;
  final bool deletable;
  final bool offline;
  final VoidCallback onDelete;
  final Future<void> Function() onRefresh;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Wrap(
      spacing: Space.md,
      runSpacing: Space.sm,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        Icon(AppIcons.merge, size: 16, color: palette.accent),
        Text(
          'Pull request merged.',
          style: TextStyle(fontSize: Font.ui, color: palette.text),
        ),
        if (deletable)
          WhenEditable(
            workspace: workspace,
            repo: repo,
            builder: (context, editable) => LiveButton(
              'Delete branch',
              offline: offline,
              readOnly: !editable,
              onPressed: onDelete,
            ),
          ),
        if (deletable && offline) NeedsConnectionNote(onRetry: onRefresh),
      ],
    );
  }
}
