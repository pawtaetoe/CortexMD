// What the editor asks of app-core beyond md-codec: math laid out by RaTeX, Mermaid drawn
// by merman, pages to link to, and files to embed. All of it runs in Rust; diagrams on a
// bridge worker, off the UI thread.
import '../rust/api/app.dart';
import '../rust/api/math.dart';
import 'markdown_codec.dart';

abstract interface class EditorBackend implements MarkdownCodec {
  // `tex` laid out in ems; throws a BridgeError when it doesn't parse.
  MathLayout mathLayout(String tex, {required bool display});

  // `source` drawn as an SVG of paths, in the dark or light theme; throws a BridgeError
  // when the diagram doesn't parse or its type isn't drawn.
  Future<String> mermaidSvg(String source, {required bool dark});

  Future<List<SearchHit>> search(String query);

  // The file an `![[…]]` embed on `page` names.
  Future<Attachment> attachment(String page, String src);
}
