// Markdown from GitHub (a file, a release's notes) drawn by the app's own editor rows, read
// only, as a page embed is. Markdown the codec can't read is shown as plain text.
import 'dart:convert';

import 'package:flutter/material.dart';

import '../../editor/editor_controller.dart';
import '../../editor/model/document.dart';
import '../../editor/widgets/inline_look.dart';
import '../../editor/widgets/page_embed_block.dart';
import '../../rust/api/review.dart' show EditAccess;
import '../../state/workspace.dart';
import '../kit/tokens.dart';

class MarkdownText extends StatefulWidget {
  const MarkdownText({super.key, required this.workspace, required this.markdown});

  final Workspace workspace;
  final String markdown;

  @override
  State<MarkdownText> createState() => _MarkdownTextState();
}

class _MarkdownTextState extends State<MarkdownText> {
  EditorController? _editor;

  @override
  void initState() {
    super.initState();
    _editor = _made();
  }

  @override
  void didUpdateWidget(MarkdownText old) {
    super.didUpdateWidget(old);
    if (old.markdown == widget.markdown) return;
    _let(_editor);
    _editor = _made();
  }

  @override
  void dispose() {
    _let(_editor);
    super.dispose();
  }

  EditorController? _made() {
    try {
      final backend = widget.workspace.backend;
      final doc = (jsonDecode(backend.docOf(widget.markdown)) as Map).cast<String, Object?>();
      return EditorController(
        document: EditorDocument.fromJson(doc),
        backend: backend,
        look: const NoteInlineLook(),
        access: EditAccess.read,
        // Marks it as held in another page: no handles, no margins, no embeds of its own.
        above: const ['github'],
      );
    } on Object {
      return null;
    }
  }

  // Its rows let go of it as this frame unmounts them.
  void _let(EditorController? editor) {
    if (editor != null) WidgetsBinding.instance.addPostFrameCallback((_) => editor.dispose());
  }

  @override
  Widget build(BuildContext context) {
    final editor = _editor;
    if (editor != null) return EmbeddedRows(key: ObjectKey(editor), editor: editor);
    final palette = Palette.of(context);
    return SelectableText(
      widget.markdown,
      style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text),
    );
  }
}
