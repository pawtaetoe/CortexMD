// The bar over a pull request's files (Phase D): how much changed, the comments waiting for
// the review, and Finish review. Finishing sends one review, Comment, Approve or Request
// changes, with every waiting comment. It goes to GitHub at once, so it is off, with the reason
// beside it, while GitHub can't be reached.
import 'package:flutter/material.dart';

import '../../core/github_calls.dart';
import '../../rust/api/github_code.dart';
import '../../state/review_keeper.dart';
import '../../state/review_state.dart';
import '../../state/workspace.dart';
import '../confirm.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../kit/popup.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';
import 'diff_comments.dart';
import 'lock_parts.dart';
import 'status_chip.dart';

class ReviewBar extends StatelessWidget {
  const ReviewBar({super.key, required this.workspace, required this.review});

  final Workspace workspace;
  final ReviewState review;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([
        review.files,
        review.pending,
        review.offline,
        review.finishing,
      ]),
      builder: (context, _) {
        final files = review.files.value ?? const <DiffFile>[];
        final waiting = review.pending.value.length;
        final offline = review.offline.value;
        final added = files.fold(0, (sum, file) => sum + file.additions);
        final removed = files.fold(0, (sum, file) => sum + file.deletions);
        return Wrap(
          spacing: Space.md,
          runSpacing: Space.sm,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            _KeptLine(review: review),
            _NewCommitsLine(workspace: workspace, review: review),
            Text(
              '${files.length} ${files.length == 1 ? 'file' : 'files'} changed, '
              '+$added −$removed',
              style: TextStyle(fontSize: Font.ui, color: palette.muted),
            ),
            if (waiting > 0)
              StatusChip(
                icon: AppIcons.waiting,
                text: '$waiting pending ${waiting == 1 ? 'comment' : 'comments'}',
                tone: ChipTone.waiting,
              ),
            LockedButton(
              'Finish review',
              workspace: workspace,
              repo: issueRepo(review.pull),
              tone: ButtonTone.primary,
              busy: review.finishing.value,
              // Only over the diff it is about.
              onPressed: offline || review.files.value == null ? null : () => _finish(context),
            ),
            if (review.finishing.value)
              Semantics(
                liveRegion: true,
                child: Text(
                  'Sending your review',
                  style: TextStyle(fontSize: Font.ui, color: palette.muted),
                ),
              ),
            if (offline) ReviewOffline(review: review),
          ],
        );
      },
    );
  }

  Future<void> _finish(BuildContext context) async {
    review.finishOpen = true;
    try {
      await showPanel<void>(
        context,
        (context) => _FinishPanel(workspace: workspace, review: review),
      );
    } finally {
      review.finishOpen = false;
    }
  }
}

// Says that the diff is older than the pull request, with a way to the new one, or that it is
// the new one; nothing otherwise.
class _NewCommitsLine extends StatelessWidget {
  const _NewCommitsLine({required this.workspace, required this.review});

  final Workspace workspace;
  final ReviewState review;

  Future<void> _show() async {
    final failure = await review.load();
    if (failure != null) workspace.notices.error('Couldn’t read the new diff. $failure');
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: review.newCommits,
    builder: (context, now, _) {
      if (now == NewCommits.none) return const SizedBox.shrink();
      final waiting = now == NewCommits.waiting;
      return SizedBox(
        width: double.infinity,
        child: Wrap(
          spacing: Space.md,
          runSpacing: Space.xs,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Semantics(
              liveRegion: true,
              child: Text(
                'New commits were pushed. '
                '${waiting ? 'This is still the old diff.' : 'This is the new diff.'}',
                style: TextStyle(fontSize: Font.ui, color: Palette.of(context).text),
              ),
            ),
            if (waiting) LabelButton('Show new diff', onPressed: _show),
          ],
        ),
      );
    },
  );
}

const _maybeSent = 'This may already be on GitHub. Check there before you send it again.';

// Says that unsent words came back from this device, may have been sent, or can't be kept, with
// a way to discard them; nothing otherwise.
class _KeptLine extends StatelessWidget {
  const _KeptLine({required this.review});

  final ReviewState review;

  String? get _words {
    if (review.unsure.value) return _maybeSent;
    final kinds = review.returned.value.values;
    if (kinds.isEmpty) return null;
    final count = kinds.where((kind) => kind != noteSummary).length;
    if (count == 0) return 'Your unsent review summary came back.';
    final summary = count < kinds.length ? ' and a summary' : '';
    return '$count unsent ${count == 1 ? 'comment' : 'comments'}$summary came back.';
  }

  Future<void> _discard(BuildContext context) async {
    final sure = await confirm(
      context,
      title: 'Discard your unsent review?',
      body:
          'All your unsent comments and the summary for ${review.pull} are deleted from this '
          'device. What is on GitHub stays.',
      action: 'Discard',
    );
    if (sure) review.discardAll();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      review.returned,
      review.unsure,
      review.keeper.failure,
      review.finishing,
    ]),
    builder: (context, _) {
      final (words, failed) = (_words, review.keeper.failure.value);
      if (words == null && failed == null) return const SizedBox.shrink();
      final palette = Palette.of(context);
      // A line of its own over the counts.
      return SizedBox(
        width: double.infinity,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (words != null)
              Wrap(
                spacing: Space.md,
                runSpacing: Space.xs,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  Semantics(
                    liveRegion: true,
                    child: Text(
                      words,
                      style: TextStyle(fontSize: Font.ui, color: palette.text),
                    ),
                  ),
                  LabelButton(
                    'Discard',
                    onPressed: review.finishing.value ? null : () => _discard(context),
                  ),
                ],
              ),
            if (failed != null)
              FailureLine('Couldn’t keep your unsent review on this device. $failed'),
          ],
        ),
      );
    },
  );
}

const _events = ['COMMENT', 'APPROVE', 'REQUEST_CHANGES'];

String _eventName(String event) => switch (event) {
  'APPROVE' => 'Approve',
  'REQUEST_CHANGES' => 'Request changes',
  _ => 'Comment',
};

class _FinishPanel extends StatefulWidget {
  const _FinishPanel({required this.workspace, required this.review});

  final Workspace workspace;
  final ReviewState review;

  @override
  State<_FinishPanel> createState() => _FinishPanelState();
}

class _FinishPanelState extends State<_FinishPanel> {
  // The words the panel opened with. The review has others once the account changed, or kept
  // ones came back.
  late final _summary = widget.review.summary;
  // Kept by the review as it is typed, so closing the panel loses nothing.
  late final _body = TextEditingController(text: _summary.words);
  late final _swaps = Listenable.merge([widget.review.notes, widget.review.finishing]);
  var _event = _events.first;
  String? _failure;

  bool get _swapped => widget.review.summary != _summary;

  @override
  void initState() {
    super.initState();
    _body.addListener(() {
      if (!_swapped) _summary.words = _body.text;
    });
    _swaps.addListener(_closeSwapped);
  }

  @override
  void dispose() {
    _swaps.removeListener(_closeSwapped);
    _body.dispose();
    super.dispose();
  }

  // So one account's words never go out as another's. A send on its way ends first, as it says
  // how it went.
  void _closeSwapped() {
    if (_swapped && !widget.review.finishing.value && panelOpen(context)) closePanel<void>(context);
  }

  Future<void> _send() async {
    if (widget.review.finishing.value || _swapped) return;
    setState(() => _failure = null);
    final failure = await widget.review.finish(_event);
    if (!mounted || !panelOpen(context)) {
      if (failure != null) {
        widget.workspace.notices.error('Couldn’t submit your review. $failure');
      }
      return;
    }
    if (failure == null) {
      closePanel<void>(context);
    } else {
      setState(() => _failure = failure);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final review = widget.review;
    return PanelCard(
      label: 'Finish your review',
      width: 480,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('Finish your review'),
            const SizedBox(height: Space.md),
            CommentField(controller: _body, label: 'Review summary', kept: true),
            const SizedBox(height: Space.md),
            Align(
              alignment: Alignment.centerLeft,
              child: SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: ChoiceStrip<String>(
                  label: 'Review type',
                  values: _events,
                  nameOf: _eventName,
                  chosen: _event,
                  onChosen: (event) => setState(() => _event = event),
                ),
              ),
            ),
            const SizedBox(height: Space.sm),
            ListenableBuilder(
              listenable: Listenable.merge([
                review.pending,
                review.offline,
                review.unsure,
                review.finishing,
                _body,
              ]),
              builder: (context, _) {
                final waiting = review.pending.value.length;
                // GitHub wants words with a comment or a request for changes, unless line
                // comments go with it.
                final needsWords = _event != 'APPROVE' && waiting == 0 && _body.text.trim().isEmpty;
                final offline = review.offline.value;
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text(
                      waiting == 0
                          ? 'No line comments are waiting.'
                          : '$waiting line ${waiting == 1 ? 'comment goes' : 'comments go'} '
                                'with this review.',
                      style: TextStyle(fontSize: Font.ui, color: palette.muted),
                    ),
                    if (_failure != null)
                      FailureLine(review.unsure.value ? '$_failure $_maybeSent' : _failure!),
                    if (offline)
                      Padding(
                        padding: const EdgeInsets.only(top: Space.sm),
                        child: ReviewOffline(
                          review: review,
                          onRetry: _failure == null || needsWords ? null : _send,
                        ),
                      ),
                    const SizedBox(height: Space.lg),
                    PanelFooter.custom(
                      primary: LockedButton(
                        'Submit review',
                        workspace: widget.workspace,
                        repo: issueRepo(review.pull),
                        tone: ButtonTone.primary,
                        busy: review.finishing.value,
                        onPressed: needsWords || offline ? null : _send,
                      ),
                    ),
                  ],
                );
              },
            ),
          ],
        ),
      ),
    );
  }
}
