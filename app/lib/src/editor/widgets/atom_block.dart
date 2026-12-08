// Blocks this slice shows but does not edit: tables, toggles, block math, Mermaid, file
// embeds, dividers and anything unknown, drawn from their nodes as they were read.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../ui/tokens.dart';

// The plain text inside `node`, block breaks as spaces.
String plainText(Object? node) {
  if (node is! Map) return '';
  if (node['type'] == 'text') return node['text'] as String? ?? '';
  final content = node['content'];
  if (content is! List) return '';
  return content.map(plainText).join(node['type'] == 'paragraph' ? '' : ' ').trim();
}

class AtomBlock extends StatelessWidget {
  const AtomBlock({super.key, required this.node, required this.selected});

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
      'blockMath' => CodeBox(
        text: attrs['latex'] as String? ?? '',
        label: 'Math',
        palette: palette,
      ),
      'codeBlock' => CodeBox(
        text: plainText(node),
        label: attrs['language'] as String? ?? '',
        palette: palette,
      ),
      'fileEmbed' => _Embed(
        name: attrs['name'] as String? ?? attrs['src'] as String? ?? '',
        palette: palette,
      ),
      'table' => _Table(node: node, palette: palette),
      'details' => _Toggle(node: node, palette: palette),
      _ => const SizedBox.shrink(),
    };
    return ValueListenableBuilder<bool>(
      valueListenable: selected,
      builder: (context, selected, child) => DecoratedBox(
        decoration: BoxDecoration(
          color: selected ? palette.accent.withAlpha(0x33) : null,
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
  });

  final String text;
  final String label;
  final Palette palette;
  // The editable text in place of `text`, for a code block being edited.
  final Widget? child;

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
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (label.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: Space.xs),
                child: ExcludeSemantics(
                  child: Text(
                    label,
                    style: TextStyle(fontSize: Font.small, color: palette.muted),
                  ),
                ),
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

class _Table extends StatelessWidget {
  const _Table({required this.node, required this.palette});

  final Map<String, Object?> node;
  final Palette palette;

  @override
  Widget build(BuildContext context) {
    final rows = (node['content'] as List?) ?? const [];
    final style = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text);
    return Table(
      border: TableBorder.all(color: palette.border, width: 0.5),
      children: [
        for (final row in rows)
          TableRow(
            children: [
              for (final cell in ((row as Map)['content'] as List?) ?? const [])
                Container(
                  color: (cell as Map)['type'] == 'tableHeader' ? palette.sidebar : null,
                  padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                  child: Text(
                    plainText(cell),
                    style: cell['type'] == 'tableHeader'
                        ? style.copyWith(fontWeight: FontWeight.w600)
                        : style,
                  ),
                ),
            ],
          ),
      ],
    );
  }
}

// A toggle's summary with its caret; its body opens once toggles are edited.
class _Toggle extends StatelessWidget {
  const _Toggle({required this.node, required this.palette});

  final Map<String, Object?> node;
  final Palette palette;

  @override
  Widget build(BuildContext context) {
    final parts = (node['content'] as List?) ?? const [];
    final summary = parts.isEmpty ? '' : plainText(parts.first);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: 24,
          height: Font.body * Font.bodyHeight,
          child: Icon(Icons.arrow_right, size: 18, color: palette.muted),
        ),
        Expanded(
          child: Text(
            summary,
            style: TextStyle(fontSize: Font.body, height: Font.bodyHeight, color: palette.text),
          ),
        ),
      ],
    );
  }
}
