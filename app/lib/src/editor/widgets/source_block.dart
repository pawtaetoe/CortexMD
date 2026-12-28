// Block math and Mermaid diagrams: drawn when at rest, their source edited in place on a
// click (or Enter from the keyboard), with the drawing following below as it is typed.
// Each change is an undoable edit of the block; Esc or a click elsewhere puts it back to
// rest.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../ui/kit/pressable.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import 'atom_block.dart';
import 'diagram_view.dart';
import 'math_error.dart';
import 'math_view.dart';

enum SourceKind { math, mermaid }

class SourceBlock extends StatefulWidget {
  const SourceBlock({
    super.key,
    required this.editor,
    required this.lineId,
    required this.node,
    required this.kind,
  });

  final EditorController editor;
  final int lineId;
  final Map<String, Object?> node;
  final SourceKind kind;

  @override
  State<SourceBlock> createState() => _SourceBlockState();
}

class _SourceBlockState extends State<SourceBlock> {
  late final _source = TextEditingController(text: _sourceOf(widget.node));
  final _focus = FocusNode(debugLabel: 'block source');
  var _editing = false;

  String _sourceOf(Map<String, Object?> node) => widget.kind == SourceKind.math
      ? ((node['attrs'] as Map?)?['latex'] as String? ?? '')
      : [
          for (final part in (node['content'] as List?) ?? const [])
            (part as Map)['text'] as String? ?? '',
        ].join();

  Map<String, Object?> _nodeOf(String source) => widget.kind == SourceKind.math
      ? {
          'type': 'blockMath',
          'attrs': {'latex': source},
        }
      : {
          'type': 'codeBlock',
          'attrs': {
            ...?(widget.node['attrs'] as Map?)?.cast<String, Object?>(),
            'language': 'mermaid',
          },
          if (source.isNotEmpty)
            'content': [
              {'type': 'text', 'text': source},
            ],
        };

  @override
  void initState() {
    super.initState();
    _focus.addListener(() {
      if (!_focus.hasFocus && _editing) setState(() => _editing = false);
    });
    if (widget.editor.takeEditOnMount(widget.lineId)) _startEditing();
  }

  @override
  void didUpdateWidget(SourceBlock old) {
    super.didUpdateWidget(old);
    // Undo and redo change the block from outside.
    final source = _sourceOf(widget.node);
    if (source != _source.text) _source.text = source;
  }

  @override
  void dispose() {
    _source.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _startEditing() {
    setState(() => _editing = true);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent || event.logicalKey != LogicalKeyboardKey.escape) {
      return KeyEventResult.ignored;
    }
    // Selected whole, as a line's block is, so Tab can leave it.
    widget.editor.selectBlock(widget.lineId);
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final math = widget.kind == SourceKind.math;
    final drawn = math
        ? _MathBlock(editor: widget.editor, tex: _source.text)
        : DiagramView(backend: widget.editor.backend, source: _source.text);
    if (!widget.editor.editable) return drawn;
    if (!_editing) {
      return Pressable(
        onPressed: _startEditing,
        label: math ? 'Edit equation' : 'Edit diagram',
        padding: const EdgeInsets.symmetric(vertical: Space.xs),
        radius: Space.radius,
        child: drawn,
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Focus(
          onKeyEvent: _key,
          skipTraversal: true,
          child: CodeBox(
            text: '',
            label: math ? 'Equation' : 'Diagram',
            palette: palette,
            child: TextField(
              controller: _source,
              focusNode: _focus,
              maxLines: null,
              style: codeStyle(palette),
              cursorColor: palette.text,
              decoration: InputDecoration.collapsed(
                hintText: math ? r'e.g. \int_0^1 x^2\,dx' : 'flowchart TD',
                hintStyle: codeStyle(palette).copyWith(color: palette.faint),
              ),
              onChanged: (source) {
                widget.editor.replaceAtom(widget.lineId, _nodeOf(source));
                setState(() {});
              },
            ),
          ),
        ),
        const SizedBox(height: Space.sm),
        ExcludeSemantics(child: drawn),
      ],
    );
  }
}

// Display math, centred; TeX that doesn't parse shows in red with why.
class _MathBlock extends StatelessWidget {
  const _MathBlock({required this.editor, required this.tex});

  final EditorController editor;
  final String tex;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    if (tex.trim().isEmpty) {
      return Center(
        child: Text(
          'Empty equation',
          style: TextStyle(fontSize: Font.ui, color: palette.faint),
        ),
      );
    }
    return switch (layoutMath(editor.backend, tex, display: true)) {
      (layout: final layout?, error: _, detail: _) => Semantics(
        label: 'Equation $tex',
        child: Center(
          child: SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            // At the page's text size; inline math gets it from the line it sits in.
            child: MathPaint(
              layout: layout,
              fontSize: MediaQuery.textScalerOf(context).scale(Font.body * 1.21),
              color: palette.text,
            ),
          ),
        ),
      ),
      (layout: _, error: final error, detail: final detail) => Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(tex, style: codeStyle(palette).copyWith(color: palette.error)),
          MathError(words: error ?? '', detail: detail),
        ],
      ),
    };
  }
}
