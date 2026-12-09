// How inline marks and atoms look inside a line's EditableText, in the note's palette:
// page links and inline math as chips standing on their one character. A page link opens
// its page; one this device may not see (`[[?token]]`) is an inert "No access". Inline math
// is laid out by RaTeX and opens its TeX for editing when clicked.
import 'package:flutter/material.dart';

import '../../ui/tokens.dart';
import '../editor_controller.dart';
import '../inline_menu.dart';
import '../line_text_controller.dart';
import '../model/inline.dart';
import '../review.dart';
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

// A thread's passage: amber for comments, indigo for a proposed change, deeper while the
// pointer is over it or its card.
Color threadTint(PageReview? review, String? id) {
  final hovered = id != null && review?.hovered.value == id;
  final hue = id != null && (review?.suggests(id) ?? false) ? Hue.indigo500 : Hue.amber600;
  return hue.withAlpha(hovered ? 0x66 : 0x2E);
}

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
          ? threadTint(EditorScope.maybeOf(context)?.review, threadOf(marks))
          : null,
    );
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
        child: _PageLinkChip(attrs: attrs, style: style),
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
  const _PageLinkChip({required this.attrs, required this.style});

  final Map<Object?, Object?> attrs;
  final TextStyle style;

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
    return Semantics(
      link: true,
      label: 'Page $label',
      onTap: editor == null ? null : () => editor.openLink(attrs),
      child: ExcludeSemantics(
        child: MouseRegion(
          cursor: SystemMouseCursors.click,
          child: GestureDetector(
            onTap: editor == null ? null : () => editor.openLink(attrs),
            // A middle-click opens it in a new tab behind this one.
            onTertiaryTapUp: editor == null ? null : (_) => editor.openLink(attrs, middle: true),
            child: MediaQuery.withNoTextScaling(
              child: Text(
                label,
                style: style.copyWith(
                  color: palette.link,
                  decoration: TextDecoration.underline,
                  decorationColor: palette.linkLine,
                ),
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
      _ => MediaQuery.withNoTextScaling(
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
    };
    void edit() {
      final box = context.findRenderObject()! as RenderBox;
      editor!.openPanel(MathPanel(box.localToGlobal(Offset.zero) & box.size, lineId!, offset));
    }

    final editable = editor != null && lineId != null;
    return Semantics(
      label: 'Math $latex',
      button: editable,
      onTap: editable ? edit : null,
      child: ExcludeSemantics(
        child: MouseRegion(
          cursor: editable ? SystemMouseCursors.click : MouseCursor.defer,
          child: GestureDetector(onTap: editable ? edit : null, child: shown),
        ),
      ),
    );
  }
}
