// What a text style can't draw around a line's words: a code chip (Code fill, a Rule
// outline, rounded), and the agent's dotted underline under words whose own line (a strike,
// a link) takes the style's.
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../../ui/kit/hands.dart';
import '../../ui/kit/tokens.dart';
import '../model/inline.dart';
import '../review.dart';

// Whether words in an agent's range carry a line of their own, so the agent's is drawn here.
bool hasOwnLine(List<Mark> marks) =>
    marks.any((mark) => const {'strike', 'underline', 'link'}.contains(mark.type));

// Draws behind the first text under `child`, whose offsets `runs` counts.
class InlineEdges extends SingleChildRenderObjectWidget {
  const InlineEdges({
    super.key,
    required this.runs,
    this.review,
    this.repaint,
    required Widget super.child,
  });

  // Read at paint time, as a line's text changes without this rebuilding.
  final List<InlineRun> Function() runs;
  final PageReview? review;
  final Listenable? repaint;

  @override
  RenderInlineEdges createRenderObject(BuildContext context) =>
      RenderInlineEdges(runs, review, repaint, Palette.of(context));

  @override
  void updateRenderObject(BuildContext context, RenderInlineEdges renderObject) =>
      renderObject.update(runs, review, repaint, Palette.of(context));
}

class RenderInlineEdges extends RenderProxyBox {
  RenderInlineEdges(this._runs, this._review, this._repaint, this._palette);

  List<InlineRun> Function() _runs;
  PageReview? _review;
  Listenable? _repaint;
  Palette _palette;

  void update(
    List<InlineRun> Function() runs,
    PageReview? review,
    Listenable? repaint,
    Palette palette,
  ) {
    if (!identical(repaint, _repaint) && attached) {
      _repaint?.removeListener(markNeedsPaint);
      repaint?.addListener(markNeedsPaint);
    }
    _runs = runs;
    _review = review;
    _repaint = repaint;
    _palette = palette;
    markNeedsPaint();
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _repaint?.addListener(markNeedsPaint);
  }

  @override
  void detach() {
    _repaint?.removeListener(markNeedsPaint);
    super.detach();
  }

  // Where code chips and the agent's separate underlines run, in text offsets; `under`
  // says the words have an underline of their own, so the dots go below it.
  ({List<TextRange> chips, List<({TextRange range, bool under})> dotted}) _ranges() {
    final chips = <TextRange>[];
    final dotted = <({TextRange range, bool under})>[];
    var at = 0;
    for (final run in _runs()) {
      final end = at + run.text.length;
      if (run.marks.any((mark) => mark.type == Mark.code.type)) {
        // One chip, however many spans its words are cut into.
        final joins = chips.isNotEmpty && chips.last.end == at;
        chips.add(TextRange(start: joins ? chips.removeLast().start : at, end: end));
      }
      final thread = threadOf(run.marks);
      if (thread != null &&
          (_review?.byAgent(thread) ?? false) &&
          (hasOwnLine(run.marks) || run.atom?['type'] == 'wikilink')) {
        dotted.add((
          range: TextRange(start: at, end: end),
          under:
              run.atom != null ||
              run.marks.any((mark) => mark.type != 'strike' && hasOwnLine([mark])),
        ));
      }
      at = end;
    }
    return (chips: chips, dotted: dotted);
  }

  // The boxes around the chips' words as painted, one a line each.
  @visibleForTesting
  List<Rect> chipRects() => _rects(_ranges().chips);

  // The boxes the agent's dots run along the bottom of.
  @visibleForTesting
  List<Rect> dottedRects() => [
    for (final (:range, :under) in _ranges().dotted)
      // Level with the neighbours' underline unless one is there already.
      for (final rect in _rects([range])) under ? rect : rect.shift(const Offset(0, -2)),
  ];

  List<Rect> _rects(List<TextRange> ranges) {
    if (ranges.isEmpty) return const [];
    final text = _textUnder(child);
    final boxesOf = switch (text) {
      final RenderEditable editable => editable.getBoxesForSelection,
      final RenderParagraph paragraph => paragraph.getBoxesForSelection,
      _ => null,
    };
    if (boxesOf == null) return const [];
    final transform = text!.getTransformTo(this);
    final rects = <Rect>[];
    for (final range in ranges) {
      Rect? line;
      for (final box in boxesOf(TextSelection(baseOffset: range.start, extentOffset: range.end))) {
        final rect = box.toRect();
        if (rect.isEmpty) continue;
        if (line != null &&
            rect.center.dy > line.top &&
            rect.center.dy < line.bottom &&
            rect.left <= line.right + 0.5 &&
            rect.right >= line.left - 0.5) {
          line = line.expandToInclude(rect);
        } else {
          if (line != null) rects.add(MatrixUtils.transformRect(transform, line));
          line = rect;
        }
      }
      if (line != null) rects.add(MatrixUtils.transformRect(transform, line));
    }
    return rects;
  }

  static RenderBox? _textUnder(RenderObject? node) {
    if (node is RenderEditable) return node;
    if (node is RenderParagraph) return node;
    RenderBox? found;
    node?.visitChildren((child) => found ??= _textUnder(child));
    return found;
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    final canvas = context.canvas;
    final fill = Paint()..color = _palette.codeFill;
    final edge = Paint()
      ..style = PaintingStyle.stroke
      ..color = _palette.border;
    // Behind the text, so its selection and caret show over the chips.
    for (final rect in chipRects()) {
      final chip = RRect.fromRectAndRadius(
        rect.shift(offset).inflate(0.5),
        const Radius.circular(Space.radiusMark),
      );
      canvas
        ..drawRRect(chip, fill)
        ..drawRRect(chip, edge);
    }
    // Below the words' own line.
    for (final rect in dottedRects()) {
      drawAgentDots(canvas, rect.shift(offset), _palette);
    }
    super.paint(context, offset);
  }
}
