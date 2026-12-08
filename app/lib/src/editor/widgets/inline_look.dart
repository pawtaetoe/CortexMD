// How inline marks and atoms look inside a line's EditableText, in the note's palette:
// page links and inline math as chips standing on their one character.
import 'package:flutter/material.dart';

import '../../ui/tokens.dart';
import '../line_text_controller.dart';
import '../model/inline.dart';

class NoteInlineLook implements InlineLook {
  const NoteInlineLook();

  @override
  TextStyle markStyle(BuildContext context, List<Mark> marks) {
    final palette = Palette.of(context);
    bool has(String type) => marks.any((mark) => mark.type == type);
    final linked = has('link');
    final decorations = [
      if (has('strike')) TextDecoration.lineThrough,
      if (has('underline') || linked) TextDecoration.underline,
    ];
    final code = has('code');
    return TextStyle(
      fontWeight: has('bold') ? FontWeight.w600 : null,
      fontStyle: has('italic') ? FontStyle.italic : null,
      decoration: decorations.isEmpty ? null : TextDecoration.combine(decorations),
      decorationColor: linked ? palette.linkLine : null,
      color: linked ? palette.link : null,
      fontFamily: code ? Font.mono : null,
      fontFamilyFallback: code ? Font.monoFallback : null,
      backgroundColor: code
          ? palette.codeFill
          : has('reviewHighlight')
          ? Hue.amber600.withAlpha(0x33)
          : null,
    );
  }

  @override
  InlineSpan atom(BuildContext context, InlineRun atom, TextStyle style) {
    final node = atom.atom!;
    final attrs = (node['attrs'] as Map?) ?? const {};
    return switch (node['type']) {
      'wikilink' => WidgetSpan(
        alignment: PlaceholderAlignment.baseline,
        baseline: TextBaseline.alphabetic,
        child: _PageLinkChip(
          label: (attrs['alias'] as String?) ?? (attrs['target'] as String? ?? ''),
          style: style,
        ),
      ),
      'inlineMath' => WidgetSpan(
        alignment: PlaceholderAlignment.baseline,
        baseline: TextBaseline.alphabetic,
        child: _MathChip(latex: attrs['latex'] as String? ?? '', style: style),
      ),
      _ => const WidgetSpan(child: SizedBox.shrink()),
    };
  }
}

class _PageLinkChip extends StatelessWidget {
  const _PageLinkChip({required this.label, required this.style});

  final String label;
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      link: true,
      label: 'Page $label',
      child: ExcludeSemantics(
        child: Text(
          label,
          style: style.copyWith(
            color: palette.link,
            decoration: TextDecoration.underline,
            decorationColor: palette.linkLine,
          ),
        ),
      ),
    );
  }
}

class _MathChip extends StatelessWidget {
  const _MathChip({required this.latex, required this.style});

  final String latex;
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: 'Math $latex',
      child: ExcludeSemantics(
        child: Text(
          latex,
          style: style.copyWith(
            fontFamily: Font.mono,
            fontFamilyFallback: Font.monoFallback,
            fontSize: (style.fontSize ?? Font.body) * 0.9,
            backgroundColor: palette.codeFill,
          ),
        ),
      ),
    );
  }
}
