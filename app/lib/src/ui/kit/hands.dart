// The two hands' marks (docs/design.md, Signature): an agent's is Blueprint and dashed,
// a person's is solid Ink. Sizes follow the text around them.
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';

import 'tokens.dart';

// One em of the surrounding text, at the text-size setting.
double handEm(BuildContext context) =>
    MediaQuery.textScalerOf(context).scale(DefaultTextStyle.of(context).style.fontSize ?? Font.ui);

extension HandStyles on Palette {
  // An agent's own words and the text it proposes.
  TextStyle agentWords([double? size]) => TextStyle(
    fontFamily: Font.mono,
    fontFamilyFallback: Font.monoFallback,
    fontSize: size,
    color: agent,
  );

  // Under the words an agent changed or comments on.
  TextStyle get agentUnderline => TextStyle(
    decoration: TextDecoration.underline,
    decorationStyle: TextDecorationStyle.dotted,
    decorationColor: agent,
    decorationThickness: 2,
  );
}

// `agentUnderline` along `words`' bottom edge, for words whose style has its own line.
void drawAgentDots(Canvas canvas, Rect words, Palette palette) {
  final paint = Paint()..color = palette.agent;
  for (var x = words.left; x + 2 <= words.right; x += 4) {
    canvas.drawRect(Rect.fromLTWH(x, words.bottom - 1, 2, 2), paint);
  }
}

// A dashed square on the wash.
class AgentMark extends StatelessWidget {
  const AgentMark({super.key, this.label = 'Your agent'});

  // Read out by screen readers.
  final String label;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final em = handEm(context);
    return _Mark(
      label: label,
      glyph: 'a',
      style: palette.agentWords(em),
      decoration: BoxDecoration(
        color: palette.agentWash,
        borderRadius: BorderRadius.circular(Space.radiusMark),
      ),
      edge: _DashedSquare(colour: palette.agent, em: em),
    );
  }
}

// A solid Ink disc with the person's initial.
class PersonMark extends StatelessWidget {
  const PersonMark({super.key, required this.name, this.label});

  final String name;
  // Read out in place of the name, as "You".
  final String? label;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return _Mark(
      label: label ?? name,
      glyph: name.trim().characters.take(1).toString().toUpperCase(),
      style: TextStyle(fontSize: handEm(context), color: palette.onAccent),
      decoration: BoxDecoration(color: palette.text, shape: BoxShape.circle),
    );
  }
}

class _Mark extends StatelessWidget {
  const _Mark({
    required this.label,
    required this.glyph,
    required this.style,
    required this.decoration,
    this.edge,
  });

  static const _sideEm = 1.5;

  final String label;
  final String glyph;
  // Its `fontSize` is one scaled em.
  final TextStyle style;
  final BoxDecoration decoration;
  final CustomPainter? edge;

  @override
  Widget build(BuildContext context) => Semantics(
    label: label,
    excludeSemantics: true,
    child: SizedBox.square(
      dimension: style.fontSize! * _sideEm,
      child: CustomPaint(
        foregroundPainter: edge,
        child: DecoratedBox(
          decoration: decoration,
          child: Center(
            child: Text(
              glyph,
              textScaler: TextScaler.noScaling,
              style: style.copyWith(fontWeight: FontWeight.w700, height: 1),
            ),
          ),
        ),
      ),
    ),
  );
}

// Strokes `path` in dashes, stretched so that it ends on a whole one.
void _drawDashed(
  Canvas canvas,
  Path path, {
  required Color colour,
  required double width,
  required double dash,
  required double gap,
}) {
  final paint = Paint()
    ..color = colour
    ..style = PaintingStyle.stroke
    ..strokeWidth = width;
  for (final metric in path.computeMetrics()) {
    final count = (metric.length / (dash + gap)).round().clamp(1, 10000);
    final period = metric.length / count;
    final dashes = Path();
    for (var i = 0; i < count; i++) {
      final start = i * period;
      dashes.addPath(metric.extractPath(start, start + period * dash / (dash + gap)), Offset.zero);
    }
    canvas.drawPath(dashes, paint);
  }
}

class _DashedSquare extends CustomPainter {
  const _DashedSquare({required this.colour, required this.em});

  final Color colour;
  final double em;

  @override
  void paint(Canvas canvas, Size size) {
    final width = em * 0.1;
    final edge = RRect.fromRectAndRadius(
      Offset.zero & size,
      const Radius.circular(Space.radiusMark),
    ).deflate(width / 2);
    _drawDashed(
      canvas,
      Path()..addRRect(edge),
      colour: colour,
      width: width,
      dash: em * 0.22,
      gap: em * 0.14,
    );
  }

  @override
  bool shouldRepaint(_DashedSquare old) => old.colour != colour || old.em != em;
}

// The dashed rail down the left edge of a block an agent wrote. The block leaves it
// `widthFor(em)` and a gap.
class AgentRailPainter extends CustomPainter {
  const AgentRailPainter(this.palette, {required this.em, this.label = 'Your agent'});

  static double widthFor(double em) => em * 0.2;

  final Palette palette;
  // From `handEm`.
  final double em;
  final String label;

  @override
  void paint(Canvas canvas, Size size) {
    final width = widthFor(em);
    _drawDashed(
      canvas,
      Path()
        ..moveTo(width / 2, 0)
        ..lineTo(width / 2, size.height),
      colour: palette.agent,
      width: width,
      dash: em * 0.45,
      gap: em * 0.3,
    );
  }

  @override
  SemanticsBuilderCallback get semanticsBuilder =>
      (size) => [
        CustomPainterSemantics(
          rect: Offset.zero & Size(widthFor(em), size.height),
          properties: SemanticsProperties(label: label, textDirection: TextDirection.ltr),
        ),
      ];

  @override
  bool shouldRepaint(AgentRailPainter old) => old.palette != palette || old.em != em;

  @override
  bool shouldRebuildSemantics(AgentRailPainter oldDelegate) =>
      oldDelegate.label != label || oldDelegate.em != em;
}
