// The editor: the page's lines in a lazy list at the note's width, under a header (the
// title and properties), with its menus and toolbar floating over it. Rows are kept per
// line, so a change that adds or moves lines rebuilds only the rows it touched.
import 'package:flutter/material.dart';

import '../../ui/tokens.dart';
import '../editor_controller.dart';
import '../editor_keys.dart';
import '../model/selection.dart';
import 'block_handle.dart';
import 'editor_overlay.dart';
import 'inline_look.dart';
import 'line_row.dart';

class EditorView extends StatefulWidget {
  const EditorView({super.key, required this.editor, required this.header});

  final EditorController editor;
  final Widget header;

  @override
  State<EditorView> createState() => _EditorViewState();
}

class _EditorViewState extends State<EditorView> {
  final _scroll = ScrollController();
  final _rows = <int, Widget>{};
  var _generation = 0;

  EditorController get _editor => widget.editor;

  @override
  void initState() {
    super.initState();
    _editor
      ..revealIndex = _reveal
      ..keyHandler = (handle, event) => editorKey(_editor, handle, event);
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  // Scrolls near line `index`, whose row isn't built, then to it once it is.
  void _reveal(int index) {
    if (!_scroll.hasClients || index < 0) return;
    final position = _scroll.position;
    final perLine =
        (position.maxScrollExtent + position.viewportDimension) / (_editor.lineCount + 1);
    _scroll.jumpTo((index * perLine).clamp(0.0, position.maxScrollExtent));
    final id = _editor.idAt(index);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _editor.handleOf(id) != null) _editor.reveal(id);
    });
  }

  Widget _row(int id) =>
      _rows[id] ??= LineRow(key: ValueKey((_editor.generation, id)), editor: _editor, lineId: id);

  // A click below the last line puts the caret at the end of the last text line.
  void _clickBelow() {
    final doc = _editor.document;
    final last = doc.textLineFrom(doc.length - 1, -1);
    if (last >= 0) _editor.moveCaret(DocPosition(doc[last].id, doc[last].length));
  }

  late final Widget _header = Padding(
    padding: const EdgeInsets.only(left: handleGutter),
    child: widget.header,
  );

  @override
  Widget build(BuildContext context) {
    final list = ValueListenableBuilder<int>(
      valueListenable: _editor.layout,
      builder: (context, _, _) {
        if (_generation != _editor.generation) {
          _generation = _editor.generation;
          _rows.clear();
        }
        final doc = _editor.document;
        _rows.removeWhere((id, _) => doc.indexOf(id) < 0);
        return LayoutBuilder(
          builder: (context, constraints) {
            final side = ((constraints.maxWidth - Space.noteWidth) / 2).clamp(
              Space.xxl,
              double.infinity,
            );
            return ListView.builder(
              controller: _scroll,
              // The header's save line takes the top 20 of the page's usual 56; each row's
              // block handle stands in the left margin.
              padding: EdgeInsets.fromLTRB(side - handleGutter, 36, side, 0),
              itemCount: _editor.lineCount + 2,
              findChildIndexCallback: (key) {
                if (key is! ValueKey<(int, int)>) return null;
                final (generation, id) = key.value;
                if (generation != _editor.generation) return null;
                final index = doc.indexOf(id);
                return index < 0 ? null : index + 1;
              },
              itemBuilder: (context, index) {
                if (index == 0) return _header;
                if (index > _editor.lineCount) {
                  return GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTap: _clickBelow,
                    child: const SizedBox(height: 120),
                  );
                }
                return _row(_editor.idAt(index - 1));
              },
            );
          },
        );
      },
    );
    return EditorScope(
      editor: _editor,
      child: Stack(
        children: [
          Positioned.fill(child: list),
          Positioned.fill(
            child: EditorOverlay(editor: _editor, scroll: _scroll),
          ),
        ],
      ),
    );
  }
}
