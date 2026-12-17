// The bar over a pull request's files (Phase D): how much changed, the comments waiting for
// the review, and Finish review. Finishing sends one review, Comment, Approve or Request
// changes, with every waiting comment. It goes to GitHub at once, so it is off, with the reason
// beside it, while GitHub can't be reached.
import 'package:flutter/material.dart';

import '../../core/github_calls.dart';
import '../../rust/api/github_code.dart';
import '../../state/review_state.dart';
import '../../state/workspace.dart';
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
      listenable: Listenable.merge([review.files, review.pending, review.offline]),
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
            Text(
              '${files.length} ${files.length == 1 ? 'file' : 'files'} changed, '
              '+$added −$removed',
              style: TextStyle(fontSize: Font.ui, color: palette.muted),
            ),
            if (waiting > 0)
              StatusChip(
                icon: Icons.hourglass_empty,
                text: '$waiting pending ${waiting == 1 ? 'comment' : 'comments'}',
                tone: ChipTone.waiting,
              ),
            LockedButton(
              'Finish review',
              workspace: workspace,
              repo: issueRepo(review.pull),
              tone: ButtonTone.primary,
              onPressed: offline ? null : () => _finish(context),
            ),
            if (offline)
              Text(
                needsConnection,
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
          ],
        );
      },
    );
  }

  void _finish(BuildContext context) =>
      showPanel<void>(context, (context) => _FinishPanel(workspace: workspace, review: review));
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
  final _body = TextEditingController();
  var _event = _events.first;
  String? _failure;
  var _busy = false;

  @override
  void dispose() {
    _body.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    setState(() {
      _busy = true;
      _failure = null;
    });
    final failure = await widget.review.finish(_event, _body.text);
    if (!mounted) return;
    if (failure == null) {
      Navigator.of(context).pop();
    } else {
      setState(() {
        _busy = false;
        _failure = failure;
      });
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
            PanelHeading('Finish your review', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.md),
            CommentField(controller: _body, label: 'Review summary'),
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
              listenable: Listenable.merge([review.pending, review.offline, _body]),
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
                    if (_failure != null) FailureLine(_failure!),
                    if (offline)
                      Padding(
                        padding: const EdgeInsets.only(top: Space.sm),
                        child: Text(
                          needsConnection,
                          style: TextStyle(fontSize: Font.small, color: palette.muted),
                        ),
                      ),
                    const SizedBox(height: Space.lg),
                    Row(
                      mainAxisAlignment: MainAxisAlignment.end,
                      children: [
                        LabelButton('Cancel', onPressed: () => Navigator.of(context).pop()),
                        const SizedBox(width: Space.sm),
                        LockedButton(
                          'Submit review',
                          workspace: widget.workspace,
                          repo: issueRepo(review.pull),
                          tone: ButtonTone.primary,
                          busy: _busy,
                          onPressed: needsWords || offline ? null : _send,
                        ),
                      ],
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
