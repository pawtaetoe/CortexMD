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
        // Every card is laid out, as one far down a lazy list couldn't be scrolled to.
        return SingleChildScrollView(
          padding: _scrollRoom,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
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
          ),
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
    final agent = thread.byAgent;
    final small = TextStyle(fontSize: Font.small, height: 1.4, color: palette.muted);
    final body = TextStyle(fontSize: Font.ui, height: 1.45, color: palette.text);
    final passage = Text(
      thread.title,
      maxLines: 3,
      overflow: TextOverflow.ellipsis,
      style: agent
          ? body
                .copyWith(color: palette.muted, backgroundColor: palette.agentWash)
                .merge(palette.agentUnderline)
          : body.copyWith(color: palette.muted),
    );
    final content = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // The passage, marked as on the page.
        if (agent)
          passage
        else
          Container(
            padding: const EdgeInsets.only(left: Space.sm),
            decoration: BoxDecoration(
              border: Border(left: BorderSide(color: palette.text, width: 3)),
            ),
            child: passage,
          ),
        if (change != null) ...[
          const SizedBox(height: Space.sm),
          Text('Suggests', style: small),
          const SizedBox(height: 2),
          _ChangeWords(change: change, style: body),
        ],
        ThreadComments(review: _review, thread: thread, railed: agent),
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
                  LabelButton(
                    'Accept change',
                    tone: ButtonTone.primary,
                    busy: busy,
                    onPressed: () => _review.accept(thread.id),
                  ),
                LabelButton(
                  change == null ? 'Resolve' : 'Dismiss',
                  busy: busy,
                  onPressed: () => _review.resolve(thread.id),
                ),
                // One filled button a card: a change's is Accept.
                if (reply.text.trim().isNotEmpty)
                  LabelButton(
                    'Reply',
                    tone: change == null ? ButtonTone.primary : ButtonTone.quiet,
                    busy: busy,
                    onPressed: _send,
                  ),
              ],
            ),
          ),
        ),
      ],
    );
    // An agent's words are never boxed: such a card has a rule under it instead.
    final boxed = !agent && !thread.comments.any((comment) => comment.byAgent);
    final focus = BorderSide(color: widget.focused ? palette.text : Colors.transparent, width: 2);
    return MouseRegion(
      onEnter: (_) => _review.hovered.value = thread.id,
      onExit: (_) {
        if (_review.hovered.value == thread.id) _review.hovered.value = null;
      },
      child: AnimatedContainer(
        duration: Motion.colourFor(context),
        padding: boxed
            ? const EdgeInsets.all(Space.md)
            : const EdgeInsets.only(right: Space.md, bottom: Space.md),
        decoration: boxed
            ? BoxDecoration(
                color: palette.raised,
                borderRadius: BorderRadius.circular(Space.radius),
                border: Border.all(
                  color: widget.focused ? palette.text.withAlpha(0xAA) : palette.border,
                  width: widget.focused ? 1.5 : 1,
                ),
              )
            : BoxDecoration(
                border: Border(
                  right: focus,
                  bottom: BorderSide(color: palette.border),
                ),
              ),
        child: agent ? _Railed(label: _review.agentName, child: content) : content,
      ),
    );
  }
}

// A card's words are plain text but for backticked code, which is boxed as on the page.
List<InlineRun> _codeRuns(String text) {
  final runs = <InlineRun>[];
  var at = 0;
  for (final match in RegExp(r'`([^`\n]+)`').allMatches(text)) {
    if (match.start > at) runs.add(InlineRun(text.substring(at, match.start), const []));
    runs.add(InlineRun(match[1]!, const [Mark.code]));
    at = match.end;
  }
  if (at < text.length) runs.add(InlineRun(text.substring(at), const []));
  return runs;
}

// `runs` as spans, in the text's own style; code is Mono, its chip drawn by InlineEdges.
List<TextSpan> _codeSpans(List<InlineRun> runs, [TextStyle? style]) => [
  for (final run in runs)
    TextSpan(
      text: run.text,
      style: run.marks.isEmpty
          ? style
          : (style ?? const TextStyle()).copyWith(
              fontFamily: Font.mono,
              fontFamilyFallback: Font.monoFallback,
            ),
    ),
];

// A suggestion: the old words struck, the new in the agent's hand.
class _ChangeWords extends StatelessWidget {
  const _ChangeWords({required this.change, required this.style});

  final ProposedChange change;
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final old = _codeRuns(change.old);
    final new_ = _codeRuns(change.new_);
    const gap = InlineRun(' ', []);
    return InlineEdges(
      runs: () => [...old, gap, ...new_],
      child: Text.rich(
        TextSpan(
          style: style,
          children: [
            ..._codeSpans(
              old,
              TextStyle(color: palette.muted, decoration: TextDecoration.lineThrough),
            ),
            TextSpan(text: gap.text),
            ..._codeSpans(new_, palette.agentWords().merge(palette.agentUnderline)),
          ],
        ),
      ),
    );
  }
}

// The agent's dashed rail beside what it wrote.
class _Railed extends StatelessWidget {
  const _Railed({required this.label, required this.child});

  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final em = handEm(context);
    return CustomPaint(
      painter: AgentRailPainter(Palette.of(context), em: em, label: label),
      child: Padding(
        padding: EdgeInsets.only(left: AgentRailPainter.widthFor(em) + Space.sm),
        child: child,
      ),
    );
  }
}

// A thread's comments by writer, each over its text; the user's own offer Delete.
class ThreadComments extends StatelessWidget {
  const ThreadComments({
    super.key,
    required this.review,
    required this.thread,
    this.railed = false,
  });

  final PageReview review;
  final ReviewThread thread;
  // The card's rail already runs beside the agent's comments.
  final bool railed;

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
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final comment in thread.comments) ...[
          const SizedBox(height: Space.sm),
          if (comment.byAgent && !railed)
            _Railed(label: review.agentName, child: _comment(context, comment))
          else
            _comment(context, comment),
        ],
      ],
    );
  }

  Widget _comment(BuildContext context, ThreadComment comment) {
    final palette = Palette.of(context);
    final agent = comment.byAgent;
    final name = review.nameOf(comment);
    final writer = agent
        ? palette.agentWords(Font.small).copyWith(height: 1.4, fontWeight: FontWeight.w700)
        : TextStyle(
            fontSize: Font.small,
            height: 1.4,
            fontWeight: FontWeight.w600,
            color: palette.text,
          );
    final body = agent
        ? palette.agentWords(Font.ui).copyWith(height: 1.45)
        : TextStyle(fontSize: Font.ui, height: 1.45, color: palette.text);
    final words = _codeRuns(comment.text);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Row(
          children: [
            // The name beside it is what's read out.
            ExcludeSemantics(
              child: DefaultTextStyle.merge(
                style: const TextStyle(fontSize: Font.small),
                child: agent ? const AgentMark() : PersonMark(name: name),
              ),
            ),
            const SizedBox(width: Space.xs),
            Expanded(child: Text(name, style: writer)),
            ValueListenableBuilder<String?>(
              valueListenable: review.me,
              builder: (context, me, _) => me != null && me == comment.writer
                  ? Pressable(
                      label: 'Delete your comment',
                      onPressed: () => _delete(context, comment),
                      padding: const EdgeInsets.all(Space.xxs),
                      radius: Space.xs,
                      child: Icon(AppIcons.delete, size: 16, color: palette.muted),
                    )
                  : const SizedBox.shrink(),
            ),
          ],
        ),
        const SizedBox(height: Space.xxs),
        InlineEdges(
          runs: () => words,
          child: SelectableText.rich(TextSpan(children: _codeSpans(words)), style: body),
        ),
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
        ),
        onSubmitted: (_) => onSubmitted(),
      ),
    );
  }
}
