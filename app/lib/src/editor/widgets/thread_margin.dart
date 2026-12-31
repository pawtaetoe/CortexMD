// The marks in a row's right margin, one per review thread whose passage the line holds: the
// agent's square, or the disc of the person who started it. A click opens the thread; the
// mark of the thread under the pointer, here or on its card, deepens. Each margin follows its
// own line's text and the hovered thread, so neither rebuilds the row.
import 'package:flutter/material.dart';

import '../../ui/kit/hands.dart';
import '../../ui/kit/motion.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/selector.dart';
import '../../ui/kit/tokens.dart';
import '../line_text_controller.dart';
import '../review.dart';

const threadGutter = 28.0;

class ThreadMargin extends StatelessWidget {
  const ThreadMargin({super.key, required this.review, required this.line});

  final PageReview review;
  final LineTextController line;

  @override
  Widget build(BuildContext context) {
    return ValueSelector<TextEditingValue, String>(
      listenable: line,
      // The ids joined, so typing that keeps the same threads rebuilds nothing.
      select: (_) => threadsIn(line.committed).map((each) => each.id).join('\n'),
      builder: (context, ids, _) => ids.isEmpty
          ? const SizedBox.shrink()
          : Column(
              mainAxisSize: MainAxisSize.min,
              children: [for (final id in ids.split('\n')) ThreadIcon(review: review, id: id)],
            ),
    );
  }
}

// One thread's icon; public so render-scope tests can count its builds.
class ThreadIcon extends StatelessWidget {
  const ThreadIcon({super.key, required this.review, required this.id});

  final PageReview review;
  final String id;

  @override
  Widget build(BuildContext context) {
    final kind = review.suggests(id) ? 'Suggestion' : 'Comment';
    final thread = review.threadOf(id);
    final title = thread?.title;
    final first = thread?.comments.firstOrNull;
    final writer = first == null ? 'You' : review.nameOf(first);
    return Tooltip(
      message: '$kind: click to open, or Alt+↓ and Alt+↑ to step through',
      excludeFromSemantics: true,
      child: Pressable(
        label: title == null ? 'Open $kind' : 'Open ${kind.toLowerCase()} on $title',
        onPressed: () => review.show(focus: id),
        padding: const EdgeInsets.all(Space.xs),
        radius: Space.xs,
        child: ValueSelector<String?, bool>(
          listenable: review.hovered,
          select: (hovered) => hovered == id,
          builder: (context, lit, _) => AnimatedOpacity(
            opacity: lit ? 1 : 0.7,
            duration: Motion.colourFor(context),
            // The gutter is fixed, so large text shrinks the mark into it.
            child: FittedBox(
              fit: BoxFit.scaleDown,
              child: DefaultTextStyle.merge(
                style: const TextStyle(fontSize: Font.small),
                child: review.byAgent(id)
                    ? AgentMark(label: review.agentName)
                    : PersonMark(name: writer),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
