// An agent's suggestions on the line holding their passage: a dashed rail beside the block, and
// the new words under the line's text. They are drawn, never part of the text, so the caret,
// copy, search and saving don't know them; the old words are struck by NoteInlineLook. Each
// follows its own line and the page's threads, so neither rebuilds the row.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../ui/kit/hands.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import '../line_text_controller.dart';
import '../model/inline.dart';
import '../review.dart';
import 'inline_edges.dart';
import 'keep_place.dart';
import 'row_heights.dart';

// Builds from the suggestions drawn on `line`, again only when they change.
class _Suggestions extends StatefulWidget {
  const _Suggestions({required this.review, required this.line, required this.builder});

  final PageReview review;
  final LineTextController line;
  final Widget Function(BuildContext context, List<LineSuggestion> suggestions) builder;

  @override
  State<_Suggestions> createState() => _SuggestionsState();
}

class _SuggestionsState extends State<_Suggestions> {
  late Listenable _source;
  late List<LineSuggestion> _drawn;

  List<LineSuggestion> _read() => widget.review.suggestionsIn(widget.line.committed);

  void _listen() {
    _source = Listenable.merge([widget.line.commits, widget.review.threads])..addListener(_changed);
    _drawn = _read();
  }

  @override
  void initState() {
    super.initState();
    _listen();
  }

  @override
  void didUpdateWidget(_Suggestions old) {
    super.didUpdateWidget(old);
    if (identical(old.line, widget.line) && identical(old.review, widget.review)) return;
    _source.removeListener(_changed);
    _listen();
  }

  @override
  void dispose() {
    _source.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    final now = _read();
    if (listEquals(now, _drawn)) return;
    // The whole row, as its comment button can be taller than its line.
    keepPlace(context, context.findAncestorRenderObjectOfType<RenderMeasuredRow>());
    setState(() => _drawn = now);
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _drawn);
}

// The rail in the gutter beside `child`, which it doesn't move. It says the suggestions to
// screen readers.
class SuggestionRail extends StatelessWidget {
  const SuggestionRail({super.key, required this.review, required this.line, required this.child});

  final PageReview review;
  final LineTextController line;
  final Widget child;

  String _said(LineSuggestion each) => each.words.isEmpty
      ? '${review.agentName} suggests deleting “${each.old.asCode}”.'
      : '${review.agentName} suggests “${each.words.asCode}” instead of “${each.old.asCode}”.';

  @override
  Widget build(BuildContext context) => _Suggestions(
    review: review,
    line: line,
    builder: (context, suggestions) {
      final em = handEm(context);
      final width = AgentRailPainter.widthFor(em);
      return Stack(
        clipBehavior: Clip.none,
        fit: StackFit.passthrough,
        children: [
          child,
          if (suggestions.isNotEmpty)
            Positioned(
              left: -width - Space.xxs,
              top: 0,
              bottom: 0,
              width: width,
              child: CustomPaint(
                painter: AgentRailPainter(
                  Palette.of(context),
                  em: em,
                  label: suggestions.map(_said).join(' '),
                ),
              ),
            ),
        ],
      );
    },
  );
}

// Moves `child`, a control in the gutter, clear of the rail while one is drawn.
class BesideRail extends StatelessWidget {
  const BesideRail({super.key, required this.review, required this.line, required this.child});

  final PageReview review;
  final LineTextController line;
  final Widget child;

  @override
  Widget build(BuildContext context) => _Suggestions(
    review: review,
    line: line,
    builder: (context, suggestions) => Transform.translate(
      offset: suggestions.isEmpty
          ? Offset.zero
          : Offset(-AgentRailPainter.widthFor(handEm(context)), 0),
      child: child,
    ),
  );
}

// The new words, one block a suggestion, in the line's own size.
class SuggestedWords extends StatelessWidget {
  const SuggestedWords({
    super.key,
    required this.editor,
    required this.review,
    required this.line,
    required this.style,
  });

  final EditorController editor;
  final PageReview review;
  final LineTextController line;
  final TextStyle style;

  @override
  Widget build(BuildContext context) => _Suggestions(
    review: review,
    line: line,
    builder: (context, suggestions) => suggestions.isEmpty
        ? const SizedBox.shrink()
        // Only drawn: its page links take no click or focus, and the rail says the words.
        : IgnorePointer(
            child: ExcludeFocus(
              child: ExcludeSemantics(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final each in suggestions)
                      if (!each.words.isEmpty) _words(context, each),
                  ],
                ),
              ),
            ),
          ),
  );

  Widget _words(BuildContext context, LineSuggestion suggestion) {
    final look = editor.look;
    final base = style.merge(Palette.of(context).agentWords());
    // In the thread's mark, so they take the agent's look, code and links included.
    final mark = Mark('reviewHighlight', {'commentId': suggestion.id});
    final runs = [
      for (final run in suggestion.words.runs) InlineRun(run.text, [...run.marks, mark], run.atom),
    ];
    return InlineEdges(
      runs: () => runs,
      review: review,
      child: Text.rich(
        TextSpan(
          // A done task's strike isn't theirs.
          style: base.copyWith(decoration: TextDecoration.none),
          children: [
            for (final run in runs)
              if (look.markStyle(context, run.marks).copyWith(backgroundColor: Palette.clear)
                  case final own)
                run.atom != null && run.text == atomChar
                    ? look.atom(context, run, base.merge(own))
                    : TextSpan(text: run.text, style: own),
          ],
        ),
      ),
    );
  }
}
