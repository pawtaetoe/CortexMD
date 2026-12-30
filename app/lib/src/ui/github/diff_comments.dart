// The comments set in among a diff's lines (Phase D): those already on the pull request with
// their replies, those waiting for the review, and the box a new one is written in. The box opens
// at a known height, so the rows below can slide down by exactly its room. Buttons that go to
// GitHub at once are off, with the reason beside them, while GitHub can't be reached.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/github_calls.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/diff_rows.dart';
import '../../state/review_state.dart';
import '../confirm.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../layout.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'github_words.dart';
import 'live_parts.dart' show BesideRetry;
import 'lock_parts.dart';
import 'status_chip.dart';

// The gap round a comment box, above and below.
const composerGap = 12.0;

// The height a new comment's box opens at: taller on a phone, where its buttons wrap. It grows
// where its text or GitHub's answer needs more.
double composerExtentOf(BuildContext context) => isPhone(context) ? 232 : 184;

// Where a card begins across: under the code, past the line numbers.
double _cardInset(BuildContext context) => isPhone(context) ? Space.sm : 96;

BoxDecoration _cardLook(Palette palette) => BoxDecoration(
  color: palette.raised,
  borderRadius: BorderRadius.circular(Space.radius),
  border: Border.all(color: palette.border),
);

// Opens a box on `span`, asking first when the open one has words.
Future<void> beginComment(BuildContext context, ReviewState review, LineSpan span) async {
  final (open, written) = (review.composer.value, review.draft);
  if (open != null && open != span && written.hasWords) {
    final sure = await confirmDiscard(context);
    review.selection.value = null;
    // Sent or added to the review meanwhile, there is nothing left to discard.
    if (!sure || review.draft != written) return;
  }
  review.begin(span);
}

// Runs `close` on the box `draft` is written in, asking first when it has words.
Future<void> _closeDraft(BuildContext context, CommentDraft draft, VoidCallback close) async {
  if (!draft.hasWords || await confirmDiscard(context)) close();
}

// A multi-line box for a comment's words; `fills` takes the height it is given. Unless `kept`,
// a popup around it asks before what is typed is lost.
class CommentField extends StatelessWidget {
  const CommentField({
    super.key,
    required this.controller,
    required this.label,
    this.fills = false,
    this.autofocus = false,
    this.kept = false,
  });

  // Whether its words outlive the popup.
  final bool kept;
  final TextEditingController controller;
  // What screen readers call it.
  final String label;
  final bool fills;
  final bool autofocus;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    OutlineInputBorder border(Color colour, [double width = 1]) => OutlineInputBorder(
      borderRadius: BorderRadius.circular(Space.radius),
      borderSide: BorderSide(color: colour, width: width),
    );
    Widget field([VoidCallback? onTyped]) => TextField(
      controller: controller,
      onChanged: (_) => onTyped?.call(),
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
        focusedBorder: border(palette.focus, 2),
      ),
    );
    return Semantics(
      label: label,
      child: kept ? field() : TypedText(controller: controller, builder: field),
    );
  }
}

// Why the review's live buttons are off, and nothing while they are on. Try again runs
// `onRetry`, what last failed here, else asks GitHub anew. A diff that couldn't be read has a
// Try again of its own.
class ReviewOffline extends StatelessWidget {
  const ReviewOffline({super.key, required this.review, this.onRetry});

  final ReviewState review;
  final Future<void> Function()? onRetry;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([review.offline, review.unreachable, review.failure]),
    builder: (context, _) {
      if (!review.offline.value) return const SizedBox.shrink();
      final words = Semantics(
        liveRegion: true,
        child: Text(
          needsConnection,
          style: TextStyle(fontSize: Font.small, color: Palette.of(context).muted),
        ),
      );
      return review.unreachable.value && review.failure.value == null
          ? BesideRetry(words, onRetry: onRetry ?? review.check)
          : words;
    },
  );
}

// Why a live button is off, or what a live write answered, by the buttons.
class _Aside extends StatelessWidget {
  const _Aside({required this.review, required this.draft, required this.onSend});

  final ReviewState review;
  final CommentDraft draft;
  // Sends the draft; null while it has no words.
  final Future<void> Function()? onSend;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([review.offline, draft.failure]),
      builder: (context, _) {
        final failed = draft.failure.value;
        if (failed == null && !review.offline.value) return const SizedBox.shrink();
        return Padding(
          padding: const EdgeInsets.only(bottom: Space.sm),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (failed != null)
                Semantics(
                  liveRegion: true,
                  child: Text(
                    failed,
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: Font.small, color: palette.error),
                  ),
                ),
              ReviewOffline(review: review, onRetry: failed == null ? null : onSend),
            ],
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
  late final _draft = widget.review.draft;
  late final _body = TextEditingController(text: _draft.words);

  @override
  void initState() {
    super.initState();
    _body.addListener(() => _draft.words = _body.text);
  }

  @override
  void dispose() {
    _body.dispose();
    super.dispose();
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
      constraints: BoxConstraints(minHeight: composerExtentOf(context)),
      margin: EdgeInsets.fromLTRB(_cardInset(context), composerGap / 2, Space.md, composerGap / 2),
      padding: const EdgeInsets.all(Space.md),
      decoration: _cardLook(palette),
      child: IntrinsicHeight(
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
              child: ConstrainedBox(
                // A line of words and its padding stay in sight.
                constraints: BoxConstraints(
                  minHeight: MediaQuery.textScalerOf(context).scale(Font.ui * 1.5) + 2 * Space.snug,
                ),
                // A box that came back with its words doesn't take the focus.
                child: CommentField(
                  controller: _body,
                  label: _where,
                  fills: true,
                  autofocus: !_draft.hasWords,
                ),
              ),
            ),
            const SizedBox(height: Space.sm),
            ListenableBuilder(
              listenable: Listenable.merge([review.offline, _draft.sending, _body]),
              builder: (context, _) {
                final send = _body.text.trim().isEmpty ? null : review.addSingle;
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    _Aside(review: review, draft: _draft, onSend: send),
                    Wrap(
                      spacing: Space.sm,
                      runSpacing: Space.sm,
                      children: [
                        LabelButton(
                          'Cancel',
                          onPressed: () => _closeDraft(context, _draft, () {
                            if (review.draft == _draft) review.cancelComposer();
                          }),
                        ),
                        LabelButton(
                          'Add to review',
                          onPressed: send == null || _draft.sending.value
                              ? null
                              : review.addToReview,
                        ),
                        LockedButton(
                          'Add single comment',
                          workspace: widget.workspace,
                          repo: issueRepo(review.pull),
                          tone: ButtonTone.primary,
                          busy: _draft.sending.value,
                          onPressed: review.offline.value ? null : send,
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

// Deletes one comment that isn't sent, once the user is sure.
Future<void> _discard(BuildContext context, ReviewState review, PendingComment comment) async {
  final sure = await confirm(
    context,
    title: 'Discard this comment?',
    body: 'It isn’t on GitHub, and is deleted from this device.',
    action: 'Discard',
  );
  if (sure) review.removePending(comment.id);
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
          ValueListenableBuilder(
            valueListenable: review.finishing,
            builder: (context, onItsWay, _) => Pressable(
              label: 'Remove pending comment',
              onPressed: onItsWay ? null : () => _discard(context, review, pending),
              padding: const EdgeInsets.all(Space.xs),
              child: Icon(
                Icons.close,
                size: 16,
                color: palette.muted.withValues(alpha: onItsWay ? Palette.disabledOpacity : 1),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

// A comment whose lines the diff no longer has: it stays until discarded, and isn't sent.
class UnplacedCard extends StatelessWidget {
  const UnplacedCard({
    super.key,
    required this.workspace,
    required this.review,
    required this.comment,
  });

  final Workspace workspace;
  final ReviewState review;
  final PendingComment comment;

  Future<void> _copy() async {
    await Clipboard.setData(ClipboardData(text: comment.body));
    workspace.notices.say('Comment copied.');
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final span = comment.span;
    final lines = span.isRange ? 'lines ${span.from} to ${span.to}' : 'line ${span.to}';
    return Container(
      margin: const EdgeInsets.fromLTRB(Space.sm, Space.xs, Space.md, Space.xs),
      padding: const EdgeInsets.all(Space.md),
      decoration: _cardLook(palette),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const StatusChip(
            icon: Icons.history,
            text: 'Not sent: its line changed',
            tone: ChipTone.waiting,
          ),
          const SizedBox(height: Space.xs),
          Text(
            '${span.path}, $lines',
            style: TextStyle(fontSize: Font.small, color: palette.muted),
          ),
          if (comment.code.isNotEmpty)
            Text(
              comment.code,
              maxLines: 3,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontFamily: Font.mono,
                fontFamilyFallback: Font.monoFallback,
                fontSize: Font.small,
                color: palette.muted,
              ),
            ),
          const SizedBox(height: Space.xs),
          SelectableText(
            comment.body,
            style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text),
          ),
          const SizedBox(height: Space.sm),
          Wrap(
            spacing: Space.sm,
            runSpacing: Space.sm,
            children: [
              LabelButton('Copy', onPressed: _copy),
              ValueListenableBuilder(
                valueListenable: review.finishing,
                builder: (context, onItsWay, _) => LabelButton(
                  'Discard',
                  onPressed: onItsWay ? null : () => _discard(context, review, comment),
                ),
              ),
            ],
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
  late final _root = widget.thread.first.id;
  late final _reply = TextEditingController(text: _draft?.words);
  // Whether Reply was pressed here: a box that came back with its words doesn't take the focus.
  var _opened = false;

  // The open reply box's; null while it is closed.
  CommentDraft? get _draft => widget.review.replies[_root];

  @override
  void initState() {
    super.initState();
    _reply.addListener(() => _draft?.words = _reply.text);
  }

  @override
  void dispose() {
    _reply.dispose();
    super.dispose();
  }

  void _open() => setState(() {
    _opened = true;
    _reply.clear();
    widget.review.beginReply(_root);
  });

  Future<void> _cancel(CommentDraft draft) => _closeDraft(context, draft, () {
    if (_draft == draft) widget.review.cancelReply(_root);
    if (mounted) setState(() {});
  });

  Future<void> _send() async {
    await widget.review.reply(_root);
    if (mounted && _draft == null) setState(_reply.clear);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final review = widget.review;
    final draft = _draft;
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
            if (draft != null) ...[
              CommentField(controller: _reply, label: 'Reply', autofocus: _opened),
              const SizedBox(height: Space.sm),
              ListenableBuilder(
                listenable: Listenable.merge([review.offline, draft.sending, _reply]),
                builder: (context, _) {
                  final send = _reply.text.trim().isEmpty ? null : _send;
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      _Aside(review: review, draft: draft, onSend: send),
                      Wrap(
                        spacing: Space.sm,
                        runSpacing: Space.sm,
                        children: [
                          LabelButton('Cancel', onPressed: () => _cancel(draft)),
                          LockedButton(
                            'Reply',
                            workspace: widget.workspace,
                            repo: issueRepo(review.pull),
                            tone: ButtonTone.primary,
                            busy: draft.sending.value,
                            onPressed: review.offline.value ? null : send,
                          ),
                        ],
                      ),
                    ],
                  );
                },
              ),
            ] else
              Align(
                alignment: Alignment.centerLeft,
                child: LockedButton(
                  'Reply',
                  workspace: widget.workspace,
                  repo: issueRepo(review.pull),
                  onPressed: _open,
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
