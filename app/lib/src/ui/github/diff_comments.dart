// The comments set in among a diff's lines (Phase D): those already on the pull request with
// their replies, those waiting for the review, and the box a new one is written in. The box has
// a fixed height, so the rows below can slide down by exactly its room when it opens. Buttons
// that go to GitHub at once are off, with the reason beside them, while GitHub can't be reached.
import 'package:flutter/material.dart';

import '../../core/github_calls.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/diff_rows.dart';
import '../../state/review_state.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../layout.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'github_words.dart';
import 'lock_parts.dart';
import 'status_chip.dart';

// The gap round a comment box, above and below.
const composerGap = 12.0;

// The height of a new comment's box: taller on a phone, where its buttons wrap.
double composerExtentOf(BuildContext context) => isPhone(context) ? 232 : 184;

// Where a card begins across: under the code, past the line numbers.
double _cardInset(BuildContext context) => isPhone(context) ? Space.sm : 96;

BoxDecoration _cardLook(Palette palette) => BoxDecoration(
  color: palette.raised,
  borderRadius: BorderRadius.circular(Space.radius),
  border: Border.all(color: palette.border),
);

// A multi-line box for a comment's words; `fills` takes the height it is given.
class CommentField extends StatelessWidget {
  const CommentField({
    super.key,
    required this.controller,
    required this.label,
    this.fills = false,
    this.autofocus = false,
  });

  final TextEditingController controller;
  // What screen readers call it.
  final String label;
  final bool fills;
  final bool autofocus;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    OutlineInputBorder border(Color colour) => OutlineInputBorder(
      borderRadius: BorderRadius.circular(Space.radiusSm),
      borderSide: BorderSide(color: colour),
    );
    return Semantics(
      label: label,
      textField: true,
      child: TextField(
        controller: controller,
        autofocus: autofocus,
        expands: fills,
        minLines: fills ? null : 2,
        maxLines: fills ? null : 6,
        textAlignVertical: TextAlignVertical.top,
        keyboardType: TextInputType.multiline,
        style: TextStyle(fontSize: Font.ui, color: palette.text),
        decoration: InputDecoration(
          isDense: true,
          hintText: 'Leave a comment',
          hintStyle: TextStyle(color: palette.faint),
          filled: true,
          fillColor: palette.page,
          contentPadding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.snug),
          enabledBorder: border(palette.fieldLine),
          focusedBorder: border(palette.focus),
        ),
      ),
    );
  }
}

// Why a live button is off, or what a live write answered, beside the buttons.
class _Aside extends StatelessWidget {
  const _Aside({required this.review, this.failure});

  final ReviewState review;
  final String? failure;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<bool>(
      valueListenable: review.offline,
      builder: (context, offline, _) {
        final failed = failure;
        if (failed == null && !offline) return const SizedBox.shrink();
        return Padding(
          padding: const EdgeInsets.only(bottom: Space.xs),
          child: Semantics(
            liveRegion: true,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (failed != null)
                  Text(
                    failed,
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: Font.small, color: palette.error),
                  ),
                if (offline)
                  Text(
                    needsConnection,
                    style: TextStyle(fontSize: Font.small, color: palette.muted),
                  ),
              ],
            ),
          ),
        );
      },
    );
  }
}

// A new comment on a line or a range: it joins the review, or goes to GitHub on its own.
class ComposerCard extends StatefulWidget {
  const ComposerCard({
    super.key,
    required this.workspace,
    required this.review,
    required this.span,
  });

  final Workspace workspace;
  final ReviewState review;
  final LineSpan span;

  @override
  State<ComposerCard> createState() => _ComposerCardState();
}

class _ComposerCardState extends State<ComposerCard> {
  final _body = TextEditingController();
  String? _failure;
  var _busy = false;

  @override
  void dispose() {
    _body.dispose();
    super.dispose();
  }

  Future<void> _single() async {
    setState(() {
      _busy = true;
      _failure = null;
    });
    final failure = await widget.review.addSingle(_body.text);
    if (mounted) {
      setState(() {
        _busy = false;
        _failure = failure;
      });
    }
  }

  String get _where {
    final span = widget.span;
    final side = span.side == sideLeft ? 'old' : 'new';
    return span.isRange
        ? 'Comment on $side lines ${span.from} to ${span.to}'
        : 'Comment on $side line ${span.to}';
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final review = widget.review;
    return Container(
      height: composerExtentOf(context),
      margin: EdgeInsets.fromLTRB(_cardInset(context), composerGap / 2, Space.md, composerGap / 2),
      padding: const EdgeInsets.all(Space.md),
      decoration: _cardLook(palette),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            _where,
            style: TextStyle(
              fontSize: Font.small,
              fontWeight: FontWeight.w600,
              color: palette.muted,
            ),
          ),
          const SizedBox(height: Space.xs),
          Expanded(
            child: CommentField(controller: _body, label: _where, fills: true, autofocus: true),
          ),
          const SizedBox(height: Space.sm),
          _Aside(review: review, failure: _failure),
          ListenableBuilder(
            listenable: Listenable.merge([review.offline, _body]),
            builder: (context, _) {
              final empty = _body.text.trim().isEmpty;
              return Wrap(
                spacing: Space.sm,
                runSpacing: Space.sm,
                children: [
                  LabelButton('Cancel', onPressed: review.cancelComposer),
                  LabelButton(
                    'Add to review',
                    onPressed: empty ? null : () => review.addToReview(_body.text),
                  ),
                  LockedButton(
                    'Add single comment',
                    workspace: widget.workspace,
                    repo: issueRepo(review.pull),
                    tone: ButtonTone.primary,
                    busy: _busy,
                    onPressed: empty || review.offline.value ? null : _single,
                  ),
                ],
              );
            },
          ),
        ],
      ),
    );
  }
}

// A comment waiting for Finish review, which can still be taken back.
class PendingCard extends StatelessWidget {
  const PendingCard({super.key, required this.review, required this.pending});

  final ReviewState review;
  final PendingComment pending;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      margin: EdgeInsets.fromLTRB(_cardInset(context), Space.xs, Space.md, Space.xs),
      padding: const EdgeInsets.all(Space.md),
      decoration: _cardLook(palette).copyWith(color: palette.tones.amber.fill.withAlpha(70)),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const StatusChip(
                  icon: Icons.hourglass_empty,
                  text: 'Pending',
                  tone: ChipTone.waiting,
                ),
                const SizedBox(height: Space.xs),
                SelectableText(
                  pending.body,
                  style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text),
                ),
              ],
            ),
          ),
          Pressable(
            label: 'Remove pending comment',
            onPressed: () => review.removePending(pending.id),
            padding: const EdgeInsets.all(Space.xs),
            child: Icon(Icons.close, size: 16, color: palette.muted),
          ),
        ],
      ),
    );
  }
}

// A comment on a line with its replies, and a box to reply in.
class ThreadCard extends StatefulWidget {
  const ThreadCard({
    super.key,
    required this.workspace,
    required this.review,
    required this.thread,
  });

  final Workspace workspace;
  final ReviewState review;
  // The comment first, then its replies.
  final List<LineComment> thread;

  @override
  State<ThreadCard> createState() => _ThreadCardState();
}

class _ThreadCardState extends State<ThreadCard> {
  final _reply = TextEditingController();
  var _replying = false;
  var _busy = false;
  String? _failure;

  @override
  void dispose() {
    _reply.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    setState(() {
      _busy = true;
      _failure = null;
    });
    final failure = await widget.review.reply(widget.thread.first.id, _reply.text);
    if (!mounted) return;
    setState(() {
      _busy = false;
      _failure = failure;
      if (failure == null) {
        _reply.clear();
        _replying = false;
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final review = widget.review;
    return Container(
      margin: EdgeInsets.fromLTRB(_cardInset(context), Space.xs, Space.md, Space.xs),
      padding: const EdgeInsets.all(Space.md),
      decoration: _cardLook(palette),
      child: Semantics(
        container: true,
        label: 'Conversation on ${widget.thread.first.path}',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final (at, comment) in widget.thread.indexed) ...[
              if (at > 0) const SizedBox(height: Space.md),
              _CommentLine(comment: comment),
            ],
            const SizedBox(height: Space.sm),
            if (_replying) ...[
              CommentField(controller: _reply, label: 'Reply', autofocus: true),
              const SizedBox(height: Space.sm),
              _Aside(review: review, failure: _failure),
              ListenableBuilder(
                listenable: Listenable.merge([review.offline, _reply]),
                builder: (context, _) => Wrap(
                  spacing: Space.sm,
                  runSpacing: Space.sm,
                  children: [
                    LabelButton('Cancel', onPressed: () => setState(() => _replying = false)),
                    LockedButton(
                      'Reply',
                      workspace: widget.workspace,
                      repo: issueRepo(review.pull),
                      tone: ButtonTone.primary,
                      busy: _busy,
                      onPressed: _reply.text.trim().isEmpty || review.offline.value ? null : _send,
                    ),
                  ],
                ),
              ),
            ] else
              Align(
                alignment: Alignment.centerLeft,
                child: LockedButton(
                  'Reply',
                  workspace: widget.workspace,
                  repo: issueRepo(review.pull),
                  onPressed: () => setState(() => _replying = true),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

class _CommentLine extends StatelessWidget {
  const _CommentLine({required this.comment});

  final LineComment comment;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Wrap(
          spacing: Space.sm,
          runSpacing: Space.xs,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Text(
              comment.author ?? 'Someone',
              style: TextStyle(
                fontSize: Font.small,
                fontWeight: FontWeight.w600,
                color: palette.muted,
              ),
            ),
            Text(
              agoWords(comment.createdAt, DateTime.now()),
              style: TextStyle(fontSize: Font.small, color: palette.faint),
            ),
            if (comment.outdated) const StatusChip(icon: Icons.history, text: 'Outdated'),
          ],
        ),
        const SizedBox(height: Space.xs),
        SelectableText(
          comment.body,
          style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text),
        ),
      ],
    );
  }
}
