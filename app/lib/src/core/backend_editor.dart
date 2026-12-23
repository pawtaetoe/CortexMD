part of 'backend.dart';

// What the editor asks of app-core (see `EditorBackend`).
mixin _RustEditor implements Backend {
  CortexApp get _app;

  @override
  Future<String> pageMarkdown(String docJson) => rust_page.pageMarkdown(docJson: docJson);

  @override
  Future<Attachment> attachment(String page, String src) => _app.attachment(page: page, src: src);

  @override
  rust_math.MathLayout mathLayout(String tex, {required bool display}) =>
      rust_math.mathLayout(tex: tex, display: display);

  @override
  Future<String> mermaidSvg(String source, {required bool dark}) =>
      rust_diagram.renderMermaid(source: source, dark: dark);

  @override
  String markdownOf(String docJson) => rust_page.markdownOf(docJson: docJson);

  @override
  String docOf(String markdown) => rust_page.docOf(markdown: markdown);

  @override
  Future<List<SearchHit>> search(String query) => _app.search(query: query);

  @override
  bool embedsPage(String src) => rust_links.embedsPage(src: src);

  @override
  Future<PageEmbed> pageEmbed(String page, String src, List<String> above) =>
      _app.pageEmbed(page: page, src: src, above: above);

  @override
  Future<String> createNamedPage(String path) => _app.createNamedPage(path: path);

  @override
  Future<String> createTitledSubPage(String parent, String title) =>
      _app.createTitledSubPage(parent: parent, title: title);

  @override
  Future<String> subPagePath(String parent, String title) =>
      _app.subPagePath(parent: parent, title: title);

  @override
  Future<PageDoc> moveBlocks(
    String path,
    String rev, {
    required String body,
    required String blocks,
    required String to,
    String? title,
  }) => _app.moveBlocks(path: path, rev: rev, body: body, blocks: blocks, to: to, title: title);

  @override
  WebImageSource webImages() => HttpImageSource();

  @override
  Future<PdfPage> pdfFirstPage(String file, int width) =>
      rust_files.pdfFirstPage(file: file, width: width);

  @override
  Future<ImportedEmbed> importFile(
    String path,
    String rev, {
    int? at,
    String? name,
    required Uint8List bytes,
  }) => _app.importFile(path: path, rev: rev, at: at, name: name, bytes: bytes);

  @override
  Future<Uint8List?> clipboardImage() => rust_files.clipboardImage();

  @override
  PageRights pageRights(String path) => _app.pageRights(path: path);

  @override
  List<ReviewThread> reviewThreads(String review) => rust_review.reviewThreads(review: review);

  @override
  Future<ThreadAnswer> startThread(String path, String anchor, String text) =>
      _app.startThread(path: path, anchor: anchor, text: text);

  @override
  Future<PageDoc> replyThread(String path, String rev, String id, String text) =>
      _app.replyThread(path: path, rev: rev, id: id, text: text);

  @override
  Future<PageDoc> resolveThread(String path, String rev, String id) =>
      _app.resolveThread(path: path, rev: rev, id: id);

  @override
  Future<PageDoc> acceptChange(String path, String rev, String id) =>
      _app.acceptChange(path: path, rev: rev, id: id);

  @override
  Future<ThreadAnswer> deleteThreadComment(String path, String id, String comment) =>
      _app.deleteThreadComment(path: path, id: id, comment: comment);

  @override
  Future<String?> signedInUser() async => (await serverState()).user;
}
