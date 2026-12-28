part of 'threads_panel.dart';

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
        Scrollable.ensureVisible(context, duration: Motion.switchFor(context), curve: Motion.curve);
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
              style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
            ),
          );
        }
        return ListView(
          padding: _scrollRoom(context),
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
  const ThreadCard({super.key, required this.review, required this.thread, required this.focused});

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

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final thread = widget.thread;
    final change = thread.change;
    final tint = change != null ? Hue.indigo500 : Hue.amber600;
    final small = TextStyle(fontSize: Font.small, height: 1.4, color: palette.muted);
    final body = TextStyle(fontSize: Font.ui, height: 1.45, color: palette.text);
    return MouseRegion(
      onEnter: (_) => _review.hovered.value = thread.id,
      onExit: (_) {
        if (_review.hovered.value == thread.id) _review.hovered.value = null;
      },
      child: AnimatedContainer(
        duration: Motion.colourFor(context),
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
            ThreadComments(review: _review, thread: thread),
            const SizedBox(height: Space.md),
            ReplyField(controller: _reply, hint: 'Reply', onSubmitted: _send),
            const SizedBox(height: Space.sm),
            ValueListenableBuilder<bool>(
              valueListenable: _review.busy,
              builder: (context, busy, _) => ValueListenableBuilder<TextEditingValue>(
                valueListenable: _reply,
                builder: (context, reply, _) => Wrap(
                  spacing: Space.sm,
                  runSpacing: Space.sm,
                  alignment: WrapAlignment.end,
                  children: [
                    if (change != null)
                      LabelButton('Accept', busy: busy, onPressed: () => _review.accept(thread.id)),
                    LabelButton('Resolve', busy: busy, onPressed: () => _review.resolve(thread.id)),
                    // Only a reply with text gets the filled button.
                    if (reply.text.trim().isNotEmpty)
                      LabelButton('Reply', tone: ButtonTone.primary, busy: busy, onPressed: _send),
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

// A thread's comments by writer, each over its text; the user's own offer Delete.
class ThreadComments extends StatelessWidget {
  const ThreadComments({super.key, required this.review, required this.thread});

  final PageReview review;
  final ReviewThread thread;

  Future<void> _delete(BuildContext context, ThreadComment comment) async {
    final last = thread.comments.length == 1;
    final sure = await confirm(
      context,
      title: 'Delete your comment?',
      body: last
          ? 'It’s the only comment, so the thread goes too. Its passage stays as plain text.'
          : 'It’s removed for everyone who sees this page.',
      action: 'Delete',
    );
    if (sure) await review.deleteComment(thread.id, comment.id);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final small = TextStyle(fontSize: Font.small, height: 1.4, color: palette.muted);
    final body = TextStyle(fontSize: Font.ui, height: 1.45, color: palette.text);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final comment in thread.comments) ...[
          const SizedBox(height: Space.sm),
          Row(
            children: [
              Expanded(
                child: Text(
                  comment.writer,
                  style: small.copyWith(fontWeight: FontWeight.w600, color: palette.text),
                ),
              ),
              ValueListenableBuilder<String?>(
                valueListenable: review.me,
                builder: (context, me, _) => me != null && me == comment.writer
                    ? Pressable(
                        label: 'Delete your comment',
                        onPressed: () => _delete(context, comment),
                        padding: const EdgeInsets.all(Space.xxs),
                        radius: Space.xs,
                        child: Icon(Icons.delete_outline, size: 16, color: palette.muted),
                      )
                    : const SizedBox.shrink(),
              ),
            ],
          ),
          const SizedBox(height: 2),
          SelectableText(comment.text, style: body),
        ],
      ],
    );
  }
}

// A short reply box under a thread; Enter sends.
class ReplyField extends StatelessWidget {
  const ReplyField({
    super.key,
    required this.controller,
    required this.hint,
    required this.onSubmitted,
  });

  final TextEditingController controller;
  final String hint;
  final VoidCallback onSubmitted;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final body = TextStyle(fontSize: Font.ui, height: 1.45, color: palette.text);
    final edge = OutlineInputBorder(
      borderRadius: BorderRadius.circular(Space.radiusSm),
      borderSide: BorderSide(color: palette.fieldLine),
    );
    return TypedText(
      controller: controller,
      builder: (onTyped) => TextField(
        controller: controller,
        onChanged: (_) => onTyped(),
        minLines: 1,
        maxLines: 4,
        style: body,
        cursorColor: palette.text,
        decoration: InputDecoration(
          isDense: true,
          hintText: hint,
          hintStyle: body.copyWith(color: palette.faint),
          contentPadding: const EdgeInsets.all(Space.sm),
          border: edge,
          enabledBorder: edge,
        ),
        onSubmitted: (_) => onSubmitted(),
      ),
    );
  }
}
