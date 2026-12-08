// md-codec as the editor reaches it, for copy and paste: the app's one Markdown
// implementation, so the editor never reads or writes Markdown itself.
abstract interface class MarkdownCodec {
  // The Markdown of a document given as Tiptap JSON.
  String markdownOf(String docJson);

  // The document of `markdown`, as Tiptap JSON.
  String docOf(String markdown);
}
