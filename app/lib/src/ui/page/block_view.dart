// One block of a page, read-only: a plain, legible first pass at the note's look
// (src/styles.css `.note-content`); the editor replaces it in 8e.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../rust/api/page.dart';
import '../tokens.dart';

// Space above each kind of block, in ems of the body size.
double _gapAbove(Block block) => switch (block.kind) {
  BlockKind.heading => 1.4,
  BlockKind.rule => 1.5,
  BlockKind.bullet || BlockKind.numbered || BlockKind.task => 0.25,
  BlockKind.tableRow => 0,
  _ => 0.75,
};

const _headingScale = {1: 1.75, 2: 1.375, 3: 1.125};
const _listGutter = 24.0;

// Whether `block` sits in the same quote or callout as `other`, so their rails join.
bool _sameRails(Block block, Block? other) =>
    other != null && block.rails.isNotEmpty && listEquals(block.rails, other.rails);

class BlockView extends StatelessWidget {
  const BlockView({super.key, required this.block, this.previous, this.next});

  final Block block;
  // The blocks around it; none above the page's first, which takes no space above it.
  final Block? previous;
  final Block? next;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final joined = _sameRails(block, previous);
    final gap = previous == null ? 0.0 : _gapAbove(block) * Font.body;
    final callout = block.rails.any((rail) => rail.callout != null);
    // A callout's fill reaches a little above its first block and below its last.
    final inset = callout ? Space.sm : 0.0;
    Widget body = Padding(
      padding: EdgeInsets.only(
        left: block.indent * _listGutter,
        top: joined ? gap : inset,
        bottom: _sameRails(block, next) ? 0 : inset,
      ),
      child: _content(context, palette),
    );
    for (final rail in block.rails.reversed) {
      body = _Rail(rail: rail, palette: palette, child: body);
    }
    return Padding(
      padding: EdgeInsets.only(top: joined ? 0 : gap),
      child: body,
    );
  }

  Widget _content(BuildContext context, Palette palette) {
    final quoted = block.rails.isNotEmpty && block.rails.every((rail) => rail.callout == null);
    final base = TextStyle(
      fontSize: Font.body,
      height: Font.bodyHeight,
      color: quoted ? palette.muted : palette.text,
    );
    switch (block.kind) {
      case BlockKind.heading:
        final scale = _headingScale[block.level] ?? 1.0;
        return Semantics(
          header: true,
          child: _Rich(
            spans: block.spans,
            style: base.copyWith(
              fontSize: Font.body * scale,
              fontWeight: FontWeight.w600,
              height: 1.3,
              letterSpacing: -0.01 * Font.body * scale,
              color: palette.text,
            ),
          ),
        );
      case BlockKind.bullet || BlockKind.numbered || BlockKind.task:
        return Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(width: _listGutter, child: _marker(base, palette)),
            Expanded(
              child: _Rich(
                spans: block.spans,
                style: block.kind == BlockKind.task && block.checked
                    ? base.copyWith(color: palette.muted, decoration: TextDecoration.lineThrough)
                    : base,
              ),
            ),
          ],
        );
      case BlockKind.toggle:
        return Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              width: _listGutter,
              height: Font.body * Font.bodyHeight,
              child: Icon(Icons.arrow_drop_down, size: 18, color: palette.muted),
            ),
            Expanded(
              child: _Rich(spans: block.spans, style: base),
            ),
          ],
        );
      case BlockKind.code || BlockKind.math:
        return _CodeBox(
          text: block.spans.map((span) => span.text).join(),
          label: block.kind == BlockKind.math ? 'Math' : block.language,
          palette: palette,
        );
      case BlockKind.calloutTitle:
        return Row(
          children: [
            Icon(Icons.info_outline, size: 17, color: palette.callout(block.language)),
            const SizedBox(width: 6),
            Expanded(
              child: _Rich(
                spans: block.spans,
                style: base.copyWith(fontWeight: FontWeight.w600, color: palette.text),
              ),
            ),
          ],
        );
      case BlockKind.rule:
        return Divider(height: 1, thickness: 1, color: palette.border);
      case BlockKind.embed:
        return _Embed(name: block.spans.map((span) => span.text).join(), palette: palette);
      case BlockKind.tableRow:
        return _TableRow(block: block, style: base, palette: palette);
      case BlockKind.paragraph:
        return _Rich(spans: block.spans, style: base);
    }
  }

  Widget _marker(TextStyle base, Palette palette) => switch (block.kind) {
    BlockKind.numbered => Text('${block.number}.', style: base.copyWith(color: palette.muted)),
    BlockKind.task => Padding(
      padding: const EdgeInsets.only(top: 4),
      child: Semantics(
        checked: block.checked,
        label: block.checked ? 'Done' : 'Not done',
        child: Icon(
          block.checked ? Icons.check_box_outlined : Icons.check_box_outline_blank,
          size: 18,
          color: block.checked ? palette.accent : palette.faint,
        ),
      ),
    ),
    _ => Text('•', style: base.copyWith(color: palette.muted)),
  };
}

// Inline text with its marks: bold, italic, strike, underline, code, links and page links.
class _Rich extends StatelessWidget {
  const _Rich({required this.spans, required this.style});

  final List<Span> spans;
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Text.rich(
      TextSpan(
        style: style,
        children: [
          for (final span in spans) TextSpan(text: span.text, style: _style(span, palette)),
        ],
      ),
    );
  }

  TextStyle? _style(Span span, Palette palette) {
    final linked = span.link != null || span.pageLink != null;
    final decorations = [
      if (span.strike) TextDecoration.lineThrough,
      if (span.underline || linked) TextDecoration.underline,
    ];
    final mono = span.code || span.math;
    return TextStyle(
      fontWeight: span.bold ? FontWeight.w600 : null,
      fontStyle: span.italic ? FontStyle.italic : null,
      decoration: decorations.isEmpty ? null : TextDecoration.combine(decorations),
      decorationColor: linked ? palette.linkLine : null,
      color: linked ? palette.link : null,
      fontFamily: mono ? Font.mono : null,
      fontFamilyFallback: mono ? Font.monoFallback : null,
      fontSize: mono ? Font.body * 0.9 : null,
      backgroundColor: span.code ? palette.codeFill : null,
    );
  }
}

class _Rail extends StatelessWidget {
  const _Rail({required this.rail, required this.palette, required this.child});

  final Rail rail;
  final Palette palette;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final callout = rail.callout;
    final bar = callout == null ? palette.quoteRail : palette.callout(callout).withAlpha(115);
    return Container(
      decoration: BoxDecoration(
        color: callout == null ? null : palette.sidebar,
        border: Border(left: BorderSide(color: bar, width: 3)),
      ),
      padding: EdgeInsets.only(left: Space.lg, right: callout == null ? 0 : Space.lg),
      child: child,
    );
  }
}

class _CodeBox extends StatelessWidget {
  const _CodeBox({required this.text, required this.label, required this.palette});

  final String text;
  final String label;
  final Palette palette;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      label: label.isEmpty ? 'Code' : '$label code',
      child: Container(
        width: double.infinity,
        decoration: BoxDecoration(
          color: palette.codeFill,
          borderRadius: BorderRadius.circular(Space.radius),
        ),
        padding: const EdgeInsets.symmetric(horizontal: Space.lg, vertical: 14),
        child: SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: Text(
            text,
            style: TextStyle(
              fontFamily: Font.mono,
              fontFamilyFallback: Font.monoFallback,
              fontSize: Font.body * 0.875,
              height: 1.55,
              color: palette.text,
            ),
          ),
        ),
      ),
    );
  }
}

class _Embed extends StatelessWidget {
  const _Embed({required this.name, required this.palette});

  final String name;
  final Palette palette;

  @override
  Widget build(BuildContext context) {
    return Container(
      decoration: BoxDecoration(
        border: Border.all(color: palette.border),
        borderRadius: BorderRadius.circular(Space.radius),
      ),
      padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: 10),
      child: Row(
        children: [
          Icon(Icons.attach_file, size: 16, color: palette.muted),
          const SizedBox(width: Space.sm),
          Expanded(
            child: Text(
              name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: Font.ui, color: palette.text),
            ),
          ),
        ],
      ),
    );
  }
}

class _TableRow extends StatelessWidget {
  const _TableRow({required this.block, required this.style, required this.palette});

  final Block block;
  final TextStyle style;
  final Palette palette;

  @override
  Widget build(BuildContext context) {
    final cell = style.copyWith(
      fontSize: Font.ui,
      height: 1.5,
      fontWeight: block.header ? FontWeight.w600 : null,
    );
    return IntrinsicHeight(
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final text in block.cells)
            Expanded(
              child: Container(
                decoration: BoxDecoration(
                  border: Border.all(color: palette.border, width: 0.5),
                  color: block.header ? palette.sidebar : null,
                ),
                padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                child: Text(text, style: cell),
              ),
            ),
        ],
      ),
    );
  }
}
