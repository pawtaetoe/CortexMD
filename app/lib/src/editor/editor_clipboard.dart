// Copy, cut and paste as Markdown, and the selection read out for threads and files.
part of 'editor_controller.dart';

extension EditorClipboard on EditorController {
  // ---- Clipboard ----

  // The selection as Markdown through md-codec: one line's text as inline Markdown (a code
  // line's as plain text), several lines with their blocks.
  String? selectionMarkdown() {
    final range = _range();
    if (range == null || _collapsed(range)) return null;
    if (range.startLine == range.endLine) {
      final line = _doc[range.startLine];
      final slice = line.inline.slice(range.startOffset, range.endOffset);
      if (line.kind == LineKind.code) return slice.text;
      final markdown = backend.markdownOf(
        jsonEncode({
          'type': 'doc',
          'content': [
            {'type': 'paragraph', 'content': slice.toJson()},
          ],
        }),
      );
      return markdown.endsWith('\n') ? markdown.substring(0, markdown.length - 1) : markdown;
    }
    final lines = [
      for (var at = range.startLine; at <= range.endLine; at++)
        _doc[at].isText
            ? _doc[at].copyWith(
                inline: _doc[at].inline.slice(
                  at == range.startLine ? range.startOffset : 0,
                  at == range.endLine ? range.endOffset : null,
                ),
              )
            : _doc[at],
    ];
    return backend.markdownOf(jsonEncode({'type': 'doc', 'content': nodesOf(lines)}));
  }

  Future<void> copy() async {
    final markdown = selectionMarkdown();
    if (markdown != null) await Clipboard.setData(ClipboardData(text: markdown));
  }

  Future<void> cut() async {
    await copy();
    deleteSelection();
  }

  // Pastes the clipboard's Markdown, read through md-codec: one paragraph goes into the
  // line at the caret; more blocks split the line around them, inside its containers.
  Future<void> paste() async {
    if (!editable) return;
    final text = (await Clipboard.getData(Clipboard.kTextPlain))?.text;
    if (await pasteFile?.call(text) ?? false) return;
    if (text == null || text.isEmpty) return;
    _edit((edit, range) {
      final caret = _collapsed(range) ? null : deleteRange(edit, range);
      final at = caret == null ? range.startLine : _doc.indexOf(caret.line);
      final offset = caret?.offset ?? range.startOffset;
      final line = _doc[at];
      if (line.kind == LineKind.code) return replaceText(edit, at, offset, offset, text, const []);
      final pasted = EditorDocument.fromJson(
        (jsonDecode(backend.docOf(text)) as Map).cast<String, Object?>(),
      ).lines;
      bool plain(Line pasted) => pasted.kind == LineKind.paragraph && pasted.path.isEmpty;
      if (pasted.length == 1 && plain(pasted.single)) {
        edit.set(
          at,
          line.copyWith(inline: line.inline.splice(offset, offset, pasted.single.inline)),
        );
        return DocPosition(line.id, offset + pasted.single.inline.length);
      }
      final head = line.inline.slice(0, offset);
      final tail = line.inline.slice(offset);
      final leading = plain(pasted.first);
      final rest = [
        for (final one in leading ? pasted.skip(1) : pasted) _doc.adopt(one, line.path),
      ];
      final lines = [line.copyWith(inline: leading ? head + pasted.first.inline : head), ...rest];
      final last = lines.last;
      if (rest.isNotEmpty && last.kind == LineKind.paragraph && listEquals(last.path, line.path)) {
        lines.last = last.copyWith(inline: last.inline + tail);
        edit.splice(at, 1, lines);
        return DocPosition(last.id, last.length);
      }
      final after = _doc.newLine(LineKind.paragraph, line.path, inline: tail);
      edit.splice(at, 1, [...lines, after]);
      return DocPosition(after.id, 0);
    });
  }

  // The selected text of one paragraph-like line, a thread's passage; null otherwise. Code and
  // page links can't be marked, so their words could only be found somewhere else.
  String? selectedPassage() {
    final range = _range();
    if (range == null || _collapsed(range) || range.startLine != range.endLine) return null;
    final line = _doc[range.startLine];
    if (!line.isText || line.kind == LineKind.code) return null;
    final chosen = line.inline.slice(range.startOffset, range.endOffset);
    final markable = chosen.runs.every((run) => run.atom == null && !run.marks.contains(Mark.code));
    return markable ? chosen.text : null;
  }

  // The page through the top-level block holding the caret, as a document's JSON, for a
  // file put in after that block; null with no caret.
  String? jsonThroughCaret() {
    final range = _range();
    if (range == null) return null;
    var end = range.endLine + 1;
    final top = _doc[range.endLine].path.firstOrNull;
    while (top != null && end < _doc.length && identical(_doc[end].path.firstOrNull, top)) {
      end++;
    }
    return jsonEncode({'type': 'doc', 'content': nodesOf(_doc.lines.sublist(0, end))});
  }
}
