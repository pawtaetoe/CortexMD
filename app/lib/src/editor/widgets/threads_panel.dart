// The page's review threads in a sheet along the editor's right edge: each thread's
// passage, its proposed change, its comments by writer (the user's own with Delete), and a
// reply with Resolve (Accept change and Dismiss for a change); or a new thread on the selected passage. Closed, a quiet button at
// the top right opens it. It listens to the review alone, so opening it or hovering a card
// rebuilds neither the page nor its rows.
// The thread list, a card, its comments and the reply box are a part, in threads_cards.dart.
import 'package:flutter/material.dart';

import '../../rust/api/review.dart';
import '../../ui/kit/app_icons.dart';
import '../../ui/kit/buttons.dart';
import '../../ui/confirm.dart';
import '../../ui/layout.dart';
import '../../ui/kit/hands.dart';
import '../../ui/kit/key_areas.dart';
import '../../ui/kit/motion.dart';
import '../../ui/kit/popup.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/tokens.dart';
import '../model/inline.dart';
import '../review.dart';
import 'inline_edges.dart';

part 'threads_cards.dart';

const threadsWidth = 340.0;
// The sheet's room above it on a phone, and under the page's header bar elsewhere.
const _phoneTop = 44.0;
const _top = Space.sm;

// The room around what scrolls in the sheet; on a phone its end clears the Capture button.
EdgeInsets _scrollRoom(BuildContext context) =>
    EdgeInsets.fromLTRB(Space.lg, Space.xs, Space.lg, isPhone(context) ? viewBottomRoom : Space.xl);

class ThreadsLayer extends StatefulWidget {
  const ThreadsLayer({super.key, required this.review});

  final PageReview review;

  @override
  State<ThreadsLayer> createState() => _ThreadsLayerState();
}

class _ThreadsLayerState extends State<ThreadsLayer> {
  final _openButton = FocusNode(debugLabel: 'Open comments');
  final _closeButton = FocusNode(debugLabel: 'Close comments');

  PageReview get _review => widget.review;

  @override
  void dispose() {
    _openButton.dispose();
    _closeButton.dispose();
    super.dispose();
  }

  // The focus goes from the button pressed to the one that takes its place.
  void _show() {
    _moveFocus(_openButton, _closeButton);
    _review.show();
  }

  Future<void> _close() async {
    if (!await _mayLeave(context, _review) || !mounted) return;
    _moveFocus(_closeButton, _openButton);
    _review.close();
  }

  void _moveFocus(FocusNode from, FocusNode to) {
    if (!from.hasFocus) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && to.context != null) to.requestFocus();
    });
  }

  @override
  Widget build(BuildContext context) {
    final duration = Motion.reduced(context) ? Duration.zero : Motion.view;
    // A phone's sheet takes the screen's width.
    final phone = isPhone(context);
    final top = phone ? _phoneTop : _top;
    return ValueListenableBuilder<ThreadsView>(
      valueListenable: _review.view,
      builder: (context, view, _) {
        final open = view is! ThreadsClosed;
        return Stack(
          children: [
            Positioned(
              top: top,
              right: Space.md,
              child: _Shown(
                shown: !open,
                duration: duration,
                child: _OpenButton(review: _review, focusNode: _openButton, onPressed: _show),
              ),
            ),
            Positioned(
              top: top,
              bottom: 0,
              right: 0,
              left: phone ? 0 : null,
              width: phone ? null : threadsWidth,
              child: AnimatedSlide(
                offset: open ? Offset.zero : const Offset(1, 0),
                duration: duration,
                curve: Motion.curve,
                child: _Shown(
                  shown: open,
                  duration: duration,
                  child: KeyArea(
                    part: KeyPart.side,
                    child: ThreadsPanel(
                      review: _review,
                      view: view,
                      closeFocus: _closeButton,
                      onClose: _close,
                    ),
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

// Fades its child in and out; hidden, it is out of reach of the pointer, the keyboard and
// screen readers too.
class _Shown extends StatelessWidget {
  const _Shown({required this.shown, required this.duration, required this.child});

  final bool shown;
  final Duration duration;
  final Widget child;

  @override
  Widget build(BuildContext context) => IgnorePointer(
    ignoring: !shown,
    child: ExcludeFocus(
      excluding: !shown,
      child: ExcludeSemantics(
        excluding: !shown,
        child: AnimatedOpacity(opacity: shown ? 1 : 0, duration: duration, child: child),
      ),
    ),
  );
}

// "3 comments", or "Comment" on a page without any where threads can start.
class _OpenButton extends StatelessWidget {
  const _OpenButton({required this.review, required this.focusNode, required this.onPressed});

  final PageReview review;
  final FocusNode focusNode;
  final VoidCallback onPressed;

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
          focusNode: focusNode,
          onPressed: onPressed,
          padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.xs),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(AppIcons.comments, size: 16, color: palette.muted),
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
  const ThreadsPanel({
    super.key,
    required this.review,
    required this.view,
    required this.closeFocus,
    required this.onClose,
  });

  final PageReview review;
  final ThreadsView view;
  final FocusNode closeFocus;
  final VoidCallback onClose;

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
              padding: const EdgeInsets.fromLTRB(Space.lg, Space.md, Space.sm, Space.sm),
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
                    focusNode: closeFocus,
                    onPressed: onClose,
                    padding: const EdgeInsets.all(Space.xs),
                    child: Icon(AppIcons.close, size: 18, color: palette.muted),
                  ),
                ],
              ),
            ),
            _Note(review: review),
            Expanded(
              child: view is ThreadDraft
                  ? _Draft(review: review, passage: view.passage)
                  : _Threads(review: review, focus: view is ThreadsOpen ? view.focus : null),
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
                  note.problem ? AppIcons.error : AppIcons.success,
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

// Whether the panel may leave what it shows: a new comment's words are asked about.
Future<bool> _mayLeave(BuildContext context, PageReview review) async =>
    review.typed.trim().isEmpty || await confirmDiscard(context);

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
  void initState() {
    super.initState();
    _text.addListener(() => widget.review.typed = _text.text);
  }

  @override
  void dispose() {
    widget.review.typed = '';
    _text.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    final text = _text.text.trim();
    if (text.isEmpty) return;
    await widget.review.start(widget.passage, text);
  }

  Future<void> _cancel() async {
    // Sent meanwhile, the panel has moved on by itself.
    if (await _mayLeave(context, widget.review) && mounted) widget.review.show();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final body = TextStyle(fontSize: Font.ui, height: 1.45, color: palette.text);
    final edge = OutlineInputBorder(
      borderRadius: BorderRadius.circular(Space.radius),
      borderSide: BorderSide(color: palette.fieldLine),
    );
    return ListView(
      padding: _scrollRoom(context),
      children: [
        Container(
          padding: const EdgeInsets.only(left: Space.sm),
          decoration: BoxDecoration(
            border: Border(left: BorderSide(color: palette.text, width: 3)),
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
            border: edge,
            enabledBorder: edge,
          ),
        ),
        const SizedBox(height: Space.sm),
        ValueListenableBuilder<bool>(
          valueListenable: widget.review.busy,
          builder: (context, busy, _) => Wrap(
            spacing: Space.sm,
            alignment: WrapAlignment.end,
            children: [
              LabelButton('Cancel', busy: busy, onPressed: _cancel),
              LabelButton('Comment', tone: ButtonTone.primary, busy: busy, onPressed: _send),
            ],
          ),
        ),
      ],
    );
  }
}
