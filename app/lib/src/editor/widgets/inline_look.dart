// How inline marks and atoms look inside a line's EditableText, in the note's palette:
// page links and inline math as chips standing on their one character. A page link opens
// its page; one this device may not see (`[[?token]]`) is an inert "No access". Inline math
// is laid out by RaTeX and opens its TeX for editing when clicked.
import 'package:flutter/material.dart';

import '../../state/sub_pages.dart';
import '../../ui/kit/hands.dart';
import '../../ui/kit/page_row.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import '../inline_menu.dart';
import '../line_text_controller.dart';
import '../model/inline.dart';
import '../model/linked_pages.dart';
import '../review.dart';
import 'inline_edges.dart';
import 'math_view.dart';

// The editor a row belongs to, for chips inside its text to act on.
class EditorScope extends InheritedWidget {
  const EditorScope({super.key, required this.editor, required super.child});

  final EditorController editor;

  static EditorController? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<EditorScope>()?.editor;

  @override
  bool updateShouldNotify(EditorScope old) => !identical(old.editor, editor);
}

// A thread's passage: the agent's wash for its threads, selected fill for a person's,
// deeper while the pointer is over it or its card.
Color threadTint(Palette palette, PageReview? review, String? id) {
  final hovered = id != null && review?.hovered.value == id;
  final agent = id != null && (review?.byAgent(id) ?? false);
  final fill = agent ? palette.agentWash : palette.selected;
  if (!hovered) return fill;
  return Color.alphaBlend((agent ? palette.agent : palette.text).withAlpha(0x2E), fill);
}

class NoteInlineLook implements InlineLook {
  const NoteInlineLook();

  @override
  TextStyle markStyle(BuildContext context, List<Mark> marks) {
    final palette = Palette.of(context);
    bool has(String type) => marks.any((mark) => mark.type == type);
    final linked = has('link');
    final reviewed = has('reviewHighlight');
    final review = reviewed ? EditorScope.maybeOf(context)?.review : null;
    final thread = reviewed ? threadOf(marks) : null;
    final agent = thread != null && (review?.byAgent(thread) ?? false);
    // A style holds one kind of line: beside a solid one, InlineEdges draws the agent's dots.
    final ownLine = agent && hasOwnLine(marks);
    final decorations = [
      if (has('strike')) TextDecoration.lineThrough,
      if (has('underline') || linked || (reviewed && !ownLine)) TextDecoration.underline,
    ];
    final code = has('code');
    final style = TextStyle(
      fontWeight: has('bold') ? FontWeight.w600 : null,
      fontStyle: has('italic') ? FontStyle.italic : null,
      decoration: decorations.isEmpty ? null : TextDecoration.combine(decorations),
      decorationColor: reviewed && !ownLine
          ? palette.text
          : linked
          ? palette.linkLine
          : null,
      // Code in an agent's range is still boxed, and its words are the agent's colour.
      color: code && agent
          ? palette.agent
          : linked
          ? palette.link
          : null,
      fontFamily: code ? Font.mono : null,
      fontFamilyFallback: code ? Font.monoFallback : null,
      // Code has no fill here: InlineEdges draws its chip, under the text's selection.
      backgroundColor: reviewed && !code ? threadTint(palette, review, thread) : null,
    );
    return agent && !ownLine ? style.merge(palette.agentUnderline) : style;
  }

  @override
  TextStyle Function(List<Mark> marks) lineStyles(BuildContext context, Inline line) {
    final review = EditorScope.maybeOf(context)?.review;
    final suggested = review?.suggestedIn(line) ?? const {};
    if (suggested.isEmpty) return (marks) => markStyle(context, marks);
    final palette = Palette.of(context);
    return (marks) {
      final style = markStyle(context, marks);
      final thread = threadOf(marks);
      if (!suggested.contains(thread)) return style;
      return style.copyWith(
        color: palette.muted,
        decoration: TextDecoration.lineThrough,
        decorationStyle: TextDecorationStyle.solid,
        decorationColor: palette.muted,
        decorationThickness: 1,
        // The wash only while the pointer is over it or its card.
        backgroundColor: review!.hovered.value == thread ? palette.agentWash : Palette.clear,
      );
    };
  }

  // A wavy line in the error colour, as every desktop's spell checker draws it.
  @override
  TextStyle misspelled(BuildContext context) => TextStyle(
    decoration: TextDecoration.underline,
    decorationStyle: TextDecorationStyle.wavy,
    decorationColor: Palette.of(context).error,
  );

  @override
  InlineSpan atom(
    BuildContext context,
    InlineRun atom,
    TextStyle style, {
    int? lineId,
    int offset = 0,
  }) {
    final node = atom.atom!;
    final attrs = (node['attrs'] as Map?) ?? const {};
    return switch (node['type']) {
      'wikilink' => WidgetSpan(
        alignment: PlaceholderAlignment.baseline,
        baseline: TextBaseline.alphabetic,
        child: _PageLinkChip(attrs: attrs, style: style, lineId: lineId),
      ),
      'inlineMath' => WidgetSpan(
        alignment: PlaceholderAlignment.baseline,
        baseline: TextBaseline.alphabetic,
        child: _MathChip(
          latex: attrs['latex'] as String? ?? '',
          style: style,
          lineId: lineId,
          offset: offset,
        ),
      ),
      _ => const WidgetSpan(child: SizedBox.shrink()),
    };
  }
}

class _PageLinkChip extends StatelessWidget {
  const _PageLinkChip({required this.attrs, required this.style, required this.lineId});

  final Map<Object?, Object?> attrs;
  final TextStyle style;
  // The line it stands in; null in a table or a suggestion.
  final int? lineId;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final target = attrs['target'] as String? ?? '';
    // The line scales what it holds by the page's text size already.
    if (target.startsWith('?')) {
      return Semantics(
        label: 'No access',
        child: ExcludeSemantics(
          child: MediaQuery.withNoTextScaling(
            child: Text('No access', style: style.copyWith(color: palette.faint)),
          ),
        ),
      );
    }
    final label = (attrs['alias'] as String?) ?? target;
    final editor = EditorScope.maybeOf(context);
    final subPages = editor?.subPages;
    final line = lineId == null ? null : editor?.document.byId(lineId!);
    if (subPages != null && line != null && holdsOnlyAtom(line) && subPages.holds(target)) {
      return ValueListenableBuilder<SubPagesView>(
        valueListenable: subPages.view,
        builder: (context, view, _) {
          final page = view.linkedBy(target);
          // A sub-page that is gone stays a plain link.
          if (page == null && view.complete) return _link(context, editor, label);
          return PageRow(
            title: page?.title ?? label,
            icon: page?.icon,
            style: style,
            inLine: true,
            onPressed: () => editor!.openLink(attrs),
            onMiddleClick: () => editor!.openLink(attrs, middle: true),
          );
        },
      );
    }
    return _link(context, editor, label);
  }

  Widget _link(BuildContext context, EditorController? editor, String label) {
    final palette = Palette.of(context);
    return Semantics(
      link: true,
      child: Pressable(
        onPressed: editor == null ? null : () => editor.openLink(attrs),
        // A middle-click opens it in a new tab behind this one.
        onMiddleClick: editor == null ? null : () => editor.openLink(attrs, middle: true),
        label: 'Page $label',
        // Inside the text: no padding, and no larger hit area than the words.
        padding: EdgeInsets.zero,
        growHit: false,
        child: ExcludeSemantics(
          child: MediaQuery.withNoTextScaling(
            child: Text(
              label,
              style: style.copyWith(
                color: palette.link,
                decoration: TextDecoration.underline,
                // Solid in an agent's range too, whose dots InlineEdges draws below.
                decorationStyle: TextDecorationStyle.solid,
                decorationThickness: 1,
                decorationColor: palette.linkLine,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _MathChip extends StatelessWidget {
  const _MathChip({
    required this.latex,
    required this.style,
    required this.lineId,
    required this.offset,
  });

  final String latex;
  final TextStyle style;
  final int? lineId;
  final int offset;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final editor = EditorScope.maybeOf(context);
    final size = style.fontSize ?? Font.body;
    final result = editor == null ? null : layoutMath(editor.backend, latex, display: false);
    final shown = switch (result) {
      (layout: final layout?, error: _, detail: _) => MathPaint(
        layout: layout,
        fontSize: size * 1.1,
        color: style.color ?? palette.text,
      ),
      // The line scales what it holds by the page's text size already.
      // TeX source is code: the same chip, its edge drawn over so nothing moves.
      _ => DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          border: Border.all(color: palette.border),
          borderRadius: BorderRadius.circular(Space.radiusMark),
        ),
        child: MediaQuery.withNoTextScaling(
          child: Text(
            latex,
            style: style.copyWith(
              fontFamily: Font.mono,
              fontFamilyFallback: Font.monoFallback,
              fontSize: size * 0.9,
              color: result == null ? null : palette.error,
              backgroundColor: palette.codeFill,
            ),
          ),
        ),
      ),
    };
    void edit() {
      final box = context.findRenderObject()! as RenderBox;
      editor!.openPanel(MathPanel(box.localToGlobal(Offset.zero) & box.size, lineId!, offset));
    }

    final label = 'Math $latex';
    if (editor == null || lineId == null) {
      return Semantics(
        label: label,
        child: ExcludeSemantics(child: shown),
      );
    }
    return Pressable(
      onPressed: edit,
      label: label,
      padding: EdgeInsets.zero,
      growHit: false,
      child: ExcludeSemantics(child: shown),
    );
  }
}
