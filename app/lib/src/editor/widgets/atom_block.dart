// Blocks kept whole: tables, block math and Mermaid (each edited by its own widget), file
// and page embeds, dividers, and anything unknown, drawn from their nodes.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../ui/kit/app_icons.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import 'embed_block.dart';
import 'page_embed_block.dart';
import 'source_block.dart';
import 'table_block.dart';

// The plain text inside `node`, block breaks as spaces.
String plainText(Object? node) {
  if (node is! Map) return '';
  if (node['type'] == 'text') return node['text'] as String? ?? '';
  final content = node['content'];
  if (content is! List) return '';
  return content.map(plainText).join(node['type'] == 'paragraph' ? '' : ' ').trim();
}

class AtomBlock extends StatelessWidget {
  const AtomBlock({
    super.key,
    required this.editor,
    required this.lineId,
    required this.node,
    required this.selected,
  });

  final EditorController editor;
  final int lineId;
  final Map<String, Object?> node;
  // Whether a selection across lines holds it.
  final ValueListenable<bool> selected;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final attrs = (node['attrs'] as Map?) ?? const {};
    final body = switch (node['type']) {
      'horizontalRule' => Padding(
        padding: const EdgeInsets.symmetric(vertical: Space.sm),
        child: Divider(height: 1, thickness: 1, color: palette.border),
      ),
      'blockMath' => SourceBlock(editor: editor, lineId: lineId, node: node, kind: SourceKind.math),
      'codeBlock' when attrs['language'] == 'mermaid' => SourceBlock(
        editor: editor,
        lineId: lineId,
        node: node,
        kind: SourceKind.mermaid,
      ),
      'codeBlock' => CodeBox(
        text: plainText(node),
        label: attrs['language'] as String? ?? '',
        palette: palette,
      ),
      'fileEmbed' when editor.backend.embedsPage(attrs['src'] as String? ?? '') => PageEmbedBlock(
        editor: editor,
        src: attrs['src'] as String,
      ),
      'fileEmbed' => EmbedBlock(
        editor: editor,
        src: attrs['src'] as String? ?? '',
        name: attrs['name'] as String?,
      ),
      'table' => TableBlock(editor: editor, lineId: lineId, node: node),
      _ => const SizedBox.shrink(),
    };
    return ValueListenableBuilder<bool>(
      valueListenable: selected,
      builder: (context, selected, child) => DecoratedBox(
        decoration: BoxDecoration(
          color: selected ? palette.selected : null,
          borderRadius: BorderRadius.circular(Space.radius),
        ),
        child: child,
      ),
      child: body,
    );
  }
}

class CodeBox extends StatelessWidget {
  const CodeBox({
    super.key,
    required this.text,
    required this.label,
    required this.palette,
    this.child,
    this.onLabel,
  });

  final String text;
  final String label;
  final Palette palette;
  // The editable text in place of `text`, for a code block being edited.
  final Widget? child;
  // Makes the label a button (the language picker), told where it is on screen.
  final void Function(Rect anchor)? onLabel;

  @override
  Widget build(BuildContext context) {
    final labelStyle = TextStyle(fontSize: Font.small, color: palette.muted);
    final onLabel = this.onLabel;
    return Semantics(
      label: label.isEmpty ? 'Code' : '$label code',
      child: Container(
        width: double.infinity,
        decoration: BoxDecoration(
          color: palette.codeFill,
          borderRadius: BorderRadius.circular(Space.radius),
        ),
        // Drawn over the box, so the edge takes no room and rows keep their heights.
        foregroundDecoration: BoxDecoration(
          border: Border.all(color: palette.border),
          borderRadius: BorderRadius.circular(Space.radius),
        ),
        padding: const EdgeInsets.symmetric(horizontal: Space.lg, vertical: 14),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (onLabel != null)
              Padding(
                padding: const EdgeInsets.only(bottom: Space.xs),
                child: TintedSurface(
                  child: Builder(
                    builder: (context) => Pressable(
                      label: 'Code language: ${label.isEmpty ? 'none' : label}',
                      padding: const EdgeInsets.symmetric(
                        horizontal: Space.xs,
                        vertical: Space.xxs,
                      ),
                      onPressed: () {
                        final box = context.findRenderObject()! as RenderBox;
                        onLabel(box.localToGlobal(Offset.zero) & box.size);
                      },
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Text(label.isEmpty ? 'Plain text' : label, style: labelStyle),
                          Icon(AppIcons.dropdown, size: 14, color: palette.muted),
                        ],
                      ),
                    ),
                  ),
                ),
              )
            else if (label.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: Space.xs),
                child: ExcludeSemantics(child: Text(label, style: labelStyle)),
              ),
            child ?? Text(text, style: codeStyle(palette)),
          ],
        ),
      ),
    );
  }
}

TextStyle codeStyle(Palette palette) => TextStyle(
  fontFamily: Font.mono,
  fontFamilyFallback: Font.monoFallback,
  fontSize: Font.body * 0.875,
  height: 1.55,
  color: palette.text,
);
