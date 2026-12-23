// What the editor asks of app-core beyond md-codec: math laid out by RaTeX, Mermaid drawn
// by merman, pages to link to, files to embed and preview, and review threads. All of it
// runs in Rust; diagrams, PDF pages and file imports on bridge workers, off the UI thread.
import 'dart:typed_data';

import '../rust/api/app.dart';
import '../rust/api/files.dart';
import '../rust/api/math.dart';
import '../rust/api/page.dart';
import '../rust/api/page_links.dart';
import '../rust/api/review.dart';
import 'markdown_codec.dart';
import 'web_image_source.dart';

abstract interface class EditorBackend implements MarkdownCodec {
  // `tex` laid out in ems; throws a BridgeError when it doesn't parse.
  MathLayout mathLayout(String tex, {required bool display});

  // `source` drawn as an SVG of paths, in the dark or light theme; throws a BridgeError
  // when the diagram doesn't parse or its type isn't drawn.
  Future<String> mermaidSvg(String source, {required bool dark});

  Future<List<SearchHit>> search(String query);

  // As `markdownOf`, worked out on a bridge worker, for saves and long pages.
  Future<String> pageMarkdown(String docJson);

  // The file an `![[…]]` embed on `page` names.
  Future<Attachment> attachment(String page, String src);

  // Whether `![[src]]` names a page or one of its sections, not a file.
  bool embedsPage(String src);

  // What the page embed `![[src]]` on `page` shows, worked out in Rust; `above` names the
  // pages of the embeds holding it, the page itself last.
  Future<PageEmbed> pageEmbed(String page, String src, List<String> above);

  // Makes the missing page an embed names, at its path; that path.
  Future<String> createNamedPage(String path);

  // A new page inside `parent` titled `title` ("Untitled" when blank); its path.
  Future<String> createTitledSubPage(String parent, String title);

  // The path a new page inside `parent` titled `title` would get; nothing is written.
  Future<String> subPagePath(String parent, String title);

  // Takes blocks out of `path` still at `rev`: its body becomes `body` and `blocks`
  // (Markdown) go to `to`, a new sub-page titled `title` when given, else that page's end.
  Future<PageDoc> moveBlocks(
    String path,
    String rev, {
    required String body,
    required String blocks,
    required String to,
    String? title,
  });

  // The first page of the PDF at `file` (an attachment's path), `width` pixels wide.
  Future<PdfPage> pdfFirstPage(String file, int width);

  // Stores `bytes` for `path` still at `rev`, its embed before body line `at` (null: at the
  // end); `name` is null for a pasted image.
  Future<ImportedEmbed> importFile(
    String path,
    String rev, {
    int? at,
    String? name,
    required Uint8List bytes,
  });

  // Fetches web images for one open page; it asks for nothing until told to.
  WebImageSource webImages();

  // The desktop clipboard's image as a PNG, null when it holds none.
  Future<Uint8List?> clipboardImage();

  // What the page's space role or share level lets the user do.
  PageRights pageRights(String path);

  // The open threads of a note's review block.
  List<ReviewThread> reviewThreads(String review);

  Future<ThreadAnswer> startThread(String path, String anchor, String text);

  Future<PageDoc> replyThread(String path, String rev, String id, String text);

  Future<PageDoc> resolveThread(String path, String rev, String id);

  Future<PageDoc> acceptChange(String path, String rev, String id);

  // Deletes the user's own comment `comment` (its id) of thread `id` on a space or shared page.
  Future<ThreadAnswer> deleteThreadComment(String path, String id, String comment);

  // The user name the server knows this device by, which signs its comments; null unpaired.
  Future<String?> signedInUser();
}
