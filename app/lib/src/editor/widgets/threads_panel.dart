// The page's review threads in a sheet along the editor's right edge: each thread's
// passage, its proposed change, its comments by writer (the user's own with Delete), and a
// reply with Resolve (and Accept for a change); or a new thread on the selected passage. Closed, a quiet button at
// the top right opens it. It listens to the review alone, so opening it or hovering a card
// rebuilds neither the page nor its rows.
import 'package:flutter/material.dart';

import '../../rust/api/review.dart';
import '../../ui/buttons.dart';
import '../../ui/confirm.dart';
import '../../ui/layout.dart';
import '../../ui/motion.dart';
import '../../ui/pressable.dart';
import '../../ui/tokens.dart';
import '../review.dart';

const threadsWidth = 340.0;
// Below the page's History and ⋯ tools at its top right, which stay usable over the sheet.
const _belowTools = 44.0;

class ThreadsLayer extends StatelessWidget {
  const ThreadsLayer({super.key, required this.review});

  final PageReview review;

  @override
  Widget build(BuildContext context) {
    final duration = Motion.reduced(context) ? Duration.zero : Motion.view;
    // A phone's sheet takes the screen's width.
    final phone = isPhone(context);
    return ValueListenableBuilder<ThreadsView>(
      valueListenable: review.view,
      builder: (context, view, _) {
        final open = view is! ThreadsClosed;
        return Stack(
          children: [
            Positioned(
              top: _belowTools,
              right: Space.md,
              child: IgnorePointer(
                ignoring: open,
                child: AnimatedOpacity(
                  opacity: open ? 0 : 1,
                  duration: duration,
                  child: _OpenButton(review: review),
                ),
              ),
            ),
            Positioned(
              top: _belowTools,
              bottom: 0,
              right: 0,
              left: phone ? 0 : null,
              width: phone ? null : threadsWidth,
              child: IgnorePointer(
                ignoring: !open,
                child: AnimatedSlide(
                  offset: open ? Offset.zero : const Offset(1, 0),
                  duration: duration,
                  curve: Motion.curve,
                  child: AnimatedOpacity(
                    opacity: open ? 1 : 0,
                    duration: duration,
                    child: ThreadsPanel(review: review, view: view),
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

// "3 comments", or "Comment" on a page without any where threads can start.
class _OpenButton extends StatelessWidget {
  const _OpenButton({required this.review});

  final PageReview review;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<List<ReviewThread>>(
      valueListenable: review.threads,
      builder: (context, threads, _) {
        if (threads.isEmpty && !review.rights.startsThreads) {
          return const SizedBox.shrink();
        }
        final label = switch (threads.length) {
          0 => 'Comments',
          1 => '1 comment',
          final count => '$count comments',
        };
        return Pressable(
          label: 'Open comments',
          onPressed: review.show,
          padding: const EdgeInsets.symmetric(
            horizontal: Space.sm,
            vertical: Space.xs,
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(Icons.mode_comment_outlined, size: 16, color: palette.muted),
              const SizedBox(width: 6),
              Text(
                label,
                style: TextStyle(fontSize: Font.ui, color: palette.muted),
              ),
            ],
          ),
        );
      },
    );
  }
}

// The open sheet; public so render-scope tests can count its builds.
class ThreadsPanel extends StatelessWidget {
  const ThreadsPanel({super.key, required this.review, required this.view});

  final PageReview review;
  final ThreadsView view;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final view = this.view;
    return Semantics(
      container: true,
      label: 'Comments',
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: palette.page,
          border: Border(left: BorderSide(color: palette.border)),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(
                Space.lg,
                Space.md,
                Space.sm,
                Space.sm,
              ),
              child: Row(
                children: [
                  Expanded(
                    child: Semantics(
                      header: true,
                      child: Text(
                        'Comments',
                        style: TextStyle(
                          fontSize: Font.ui,
                          fontWeight: FontWeight.w600,
                          color: palette.text,
                        ),
                      ),
                    ),
                  ),
                  Pressable(
                    label: 'Close comments',
                    onPressed: review.close,
                    padding: const EdgeInsets.all(Space.xs),
                    child: Icon(Icons.close, size: 18, color: palette.muted),
                  ),
                ],
              ),
            ),
            _Note(review: review),
            Expanded(
              child: view is ThreadDraft
                  ? _Draft(review: review, passage: view.passage)
                  : _Threads(
                      review: review,
                      focus: view is ThreadsOpen ? view.focus : null,
                    ),
            ),
          ],
        ),
      ),
    );
  }
}

// What the last answer did, or why it failed.
class _Note extends StatelessWidget {
  const _Note({required this.review});

  final PageReview review;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder(
      valueListenable: review.note,
      builder: (context, note, _) {
        if (note == null) return const SizedBox.shrink();
        return Semantics(
          liveRegion: true,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(Space.lg, 0, Space.lg, Space.sm),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Icon(
                  note.problem
                      ? Icons.error_outline
                      : Icons.check_circle_outline,
                  size: 16,
                  color: note.problem ? palette.error : palette.ok,
                ),
                const SizedBox(width: Space.xs),
                Expanded(
                  child: Text(
                    note.words,
                    style: TextStyle(
                      fontSize: Font.small,
                      height: 1.4,
                      color: note.problem ? palette.error : palette.muted,
                    ),
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}

class _Threads extends StatefulWidget {
  const _Threads({required this.review, required this.focus});

  final PageReview review;
  final String? focus;

  @override
  State<_Threads> createState() => _ThreadsState();
}

class _ThreadsState extends State<_Threads> {
  final _keys = <String, GlobalKey>{};

  @override
  void initState() {
    super.initState();
    _toFocus();
  }

  @override
  void didUpdateWidget(_Threads old) {
    super.didUpdateWidget(old);
    if (old.focus != widget.focus) _toFocus();
  }

  // The thread whose mark was clicked scrolls into view.
  void _toFocus() {
    final focus = widget.focus;
    if (focus == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final context = _keys[focus]?.currentContext;
      if (context != null && mounted) {
        Scrollable.ensureVisible(
          context,
          duration: Motion.view,
          curve: Motion.curve,
        );
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<List<ReviewThread>>(
      valueListenable: widget.review.threads,
      builder: (context, threads, _) {
        if (threads.isEmpty) {
          return Padding(
            padding: const EdgeInsets.all(Space.lg),
            child: Text(
              widget.review.rights.startsThreads
                  ? 'No comments yet. Select a passage on the page, then choose Comment.'
                  : 'No comments on this page.',
              style: TextStyle(
                fontSize: Font.ui,
                height: 1.5,
                color: palette.muted,
              ),
            ),
          );
        }
        return ListView(
          padding: const EdgeInsets.fromLTRB(
            Space.lg,
            Space.xs,
            Space.lg,
            Space.xl,
          ),
          children: [
            for (final thread in threads)
              Padding(
                key: _keys.putIfAbsent(thread.id, GlobalKey.new),
                padding: const EdgeInsets.only(bottom: Space.md),
                child: ThreadCard(
                  review: widget.review,
                  thread: thread,
                  focused: thread.id == widget.focus,
                ),
              ),
          ],
        );
      },
    );
  }
}

// One thread; lights its passage on the page while the pointer is over it.
class ThreadCard extends StatefulWidget {
  const ThreadCard({
    super.key,
    required this.review,
    required this.thread,
    required this.focused,
  });

  final PageReview review;
  final ReviewThread thread;
  final bool focused;

  @override
  State<ThreadCard> createState() => _ThreadCardState();
}

class _ThreadCardState extends State<ThreadCard> {
  final _reply = TextEditingController();

  PageReview get _review => widget.review;

  @override
  void dispose() {
    _reply.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    final text = _reply.text.trim();
    if (text.isEmpty) return;
    if (await _review.reply(widget.thread.id, text)) _reply.clear();
  }

  Future<void> _delete(int index) async {
    final last = widget.thread.comments.length == 1;
    final sure = await confirm(
      context,
      title: 'Delete your comment?',
      body: last
          ? 'It’s the only comment, so the thread goes too. Its passage stays as plain text.'
          : 'It’s removed for everyone who sees this page.',
      action: 'Delete',
    );
    if (sure) await _review.deleteComment(widget.thread.id, index);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final thread = widget.thread;
    final change = thread.change;
    final tint = change != null ? Hue.indigo500 : Hue.amber600;
    final small = TextStyle(
      fontSize: Font.small,
      height: 1.4,
      color: palette.muted,
    );
    final body = TextStyle(
      fontSize: Font.ui,
      height: 1.45,
      color: palette.text,
    );
    return MouseRegion(
      onEnter: (_) => _review.hovered.value = thread.id,
      onExit: (_) {
        if (_review.hovered.value == thread.id) _review.hovered.value = null;
      },
      child: AnimatedContainer(
        duration: Motion.colour,
        padding: const EdgeInsets.all(Space.md),
        decoration: BoxDecoration(
          color: palette.raised,
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(
            color: widget.focused ? tint.withAlpha(0xAA) : palette.border,
            width: widget.focused ? 1.5 : 1,
          ),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            // The passage, with the tint its mark has on the page.
            Container(
              padding: const EdgeInsets.only(left: Space.sm),
              decoration: BoxDecoration(
                border: Border(left: BorderSide(color: tint, width: 3)),
              ),
              child: Text(
                thread.title,
                maxLines: 3,
                overflow: TextOverflow.ellipsis,
                style: body.copyWith(color: palette.muted),
              ),
            ),
            if (change != null) ...[
              const SizedBox(height: Space.sm),
              Text('Suggests', style: small),
              const SizedBox(height: 2),
              Text.rich(
                TextSpan(
                  style: body,
                  children: [
                    TextSpan(
                      text: change.old,
                      style: TextStyle(
                        color: palette.error,
                        decoration: TextDecoration.lineThrough,
                      ),
                    ),
                    const TextSpan(text: '  →  '),
                    TextSpan(
                      text: change.new_,
                      style: TextStyle(color: palette.ok),
                    ),
                  ],
                ),
              ),
            ],
            for (final (index, comment) in thread.comments.indexed) ...[
              const SizedBox(height: Space.sm),
              Row(
                children: [
                  Expanded(
                    child: Text(
                      comment.writer,
                      style: small.copyWith(
                        fontWeight: FontWeight.w600,
                        color: palette.text,
                      ),
                    ),
                  ),
                  ValueListenableBuilder<String?>(
                    valueListenable: _review.me,
                    builder: (context, me, _) =>
                        me != null && me == comment.writer
                        ? Pressable(
                            label: 'Delete your comment',
                            onPressed: () => _delete(index),
                            padding: const EdgeInsets.all(2),
                            radius: Space.xs,
                            child: Icon(
                              Icons.delete_outline,
                              size: 16,
                              color: palette.muted,
                            ),
                          )
                        : const SizedBox.shrink(),
                  ),
                ],
              ),
              const SizedBox(height: 2),
              SelectableText(comment.text, style: body),
            ],
            const SizedBox(height: Space.md),
            TextField(
              controller: _reply,
              minLines: 1,
              maxLines: 4,
              style: body,
              cursorColor: palette.text,
              decoration: InputDecoration(
                isDense: true,
                hintText: 'Reply',
                hintStyle: body.copyWith(color: palette.faint),
                contentPadding: const EdgeInsets.symmetric(
                  horizontal: Space.sm,
                  vertical: 8,
                ),
                border: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(Space.radiusSm),
                  borderSide: BorderSide(color: palette.border),
                ),
                enabledBorder: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(Space.radiusSm),
                  borderSide: BorderSide(color: palette.border),
                ),
              ),
              onSubmitted: (_) => _send(),
            ),
            const SizedBox(height: Space.sm),
            ValueListenableBuilder<bool>(
              valueListenable: _review.busy,
              builder: (context, busy, _) =>
                  ValueListenableBuilder<TextEditingValue>(
                    valueListenable: _reply,
                    builder: (context, reply, _) => Wrap(
                      spacing: Space.sm,
                      runSpacing: Space.sm,
                      alignment: WrapAlignment.end,
                      children: [
                        if (change != null)
                          LabelButton(
                            'Accept',
                            busy: busy,
                            onPressed: () => _review.accept(thread.id),
                          ),
                        LabelButton(
                          'Resolve',
                          busy: busy,
                          onPressed: () => _review.resolve(thread.id),
                        ),
                        // Only a reply with text gets the filled button.
                        if (reply.text.trim().isNotEmpty)
                          LabelButton(
                            'Reply',
                            tone: ButtonTone.primary,
                            busy: busy,
                            onPressed: _send,
                          ),
                      ],
                    ),
                  ),
            ),
          ],
        ),
      ),
    );
  }
}

// A new thread on the selected passage.
class _Draft extends StatefulWidget {
  const _Draft({required this.review, required this.passage});

  final PageReview review;
  final String passage;

  @override
  State<_Draft> createState() => _DraftState();
}

class _DraftState extends State<_Draft> {
  final _text = TextEditingController();

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    final text = _text.text.trim();
    if (text.isEmpty) return;
    await widget.review.start(widget.passage, text);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final body = TextStyle(
      fontSize: Font.ui,
      height: 1.45,
      color: palette.text,
    );
    return ListView(
      padding: const EdgeInsets.fromLTRB(
        Space.lg,
        Space.xs,
        Space.lg,
        Space.xl,
      ),
      children: [
        Container(
          padding: const EdgeInsets.only(left: Space.sm),
          decoration: const BoxDecoration(
            border: Border(left: BorderSide(color: Hue.amber600, width: 3)),
          ),
          child: Text(
            '“${widget.passage}”',
            maxLines: 4,
            overflow: TextOverflow.ellipsis,
            style: body.copyWith(color: palette.muted),
          ),
        ),
        const SizedBox(height: Space.md),
        TextField(
          controller: _text,
          autofocus: true,
          minLines: 3,
          maxLines: 8,
          style: body,
          cursorColor: palette.text,
          decoration: InputDecoration(
            hintText: 'Add a comment',
            hintStyle: body.copyWith(color: palette.faint),
            contentPadding: const EdgeInsets.all(Space.sm),
            border: OutlineInputBorder(
              borderRadius: BorderRadius.circular(Space.radiusSm),
              borderSide: BorderSide(color: palette.border),
            ),
            enabledBorder: OutlineInputBorder(
              borderRadius: BorderRadius.circular(Space.radiusSm),
              borderSide: BorderSide(color: palette.border),
            ),
          ),
        ),
        const SizedBox(height: Space.sm),
        ValueListenableBuilder<bool>(
          valueListenable: widget.review.busy,
          builder: (context, busy, _) => Wrap(
            spacing: Space.sm,
            alignment: WrapAlignment.end,
            children: [
              LabelButton(
                'Cancel',
                busy: busy,
                onPressed: () => widget.review.show(),
              ),
              LabelButton(
                'Comment',
                tone: ButtonTone.primary,
                busy: busy,
                onPressed: _send,
              ),
            ],
          ),
        ),
      ],
    );
  }
}
