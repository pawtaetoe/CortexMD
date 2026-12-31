// md-codec as the editor reaches it, for copy and paste: the app's one Markdown
// implementation, so the editor never reads or writes Markdown itself.
import 'dart:convert';

import 'model/inline.dart';

abstract interface class MarkdownCodec {
  // The Markdown of a document given as Tiptap JSON.
  String markdownOf(String docJson);

  // The document of `markdown`, as Tiptap JSON.
  String docOf(String markdown);
}

extension InlineMarkdown on MarkdownCodec {
  // `markdown` as one paragraph holds it; what would be another block stays as written.
  Inline inlineOf(String markdown) {
    final doc = (jsonDecode(docOf(markdown)) as Map).cast<String, Object?>();
    final content = doc['content'] as List? ?? const [];
    if (content.isEmpty) return Inline.empty;
    final first = content.first as Map;
    return content.length == 1 && first['type'] == 'paragraph'
        ? Inline.fromJson(first['content'] as List?)
        : Inline.plain(markdown);
  }
}
