// What the window asks of app-core. The app talks to `RustBackend`; widget tests give the
// shell an in-memory one.
import '../rust/api/app.dart';
import '../rust/api/page.dart';
import '../rust/api/tree.dart';

abstract interface class Backend {
  // The Server side's tree first while a server is open, then the Local side's.
  Future<List<SideTree>> pageTrees();

  Future<PageDoc> readPage(String path);

  Future<List<SearchHit>> search(String query);

  // A new Untitled page at the top of `side`; its path.
  Future<String> createPage(SideKind side);

  Future<List<BinEntry>> bin();

  // app-core's events (`vault-changed`, `sync-status`, ...), listened to once.
  Stream<AppEvent> get events;

  // Coming back to the window catches up with the server and GitHub.
  void foreground();
}

// app-core through flutter_rust_bridge.
class RustBackend implements Backend {
  RustBackend(this._app);

  final CortexApp _app;

  @override
  Future<List<SideTree>> pageTrees() => _app.pageTrees();

  @override
  Future<PageDoc> readPage(String path) => _app.readPage(path: path);

  @override
  Future<List<SearchHit>> search(String query) => _app.search(query: query);

  @override
  Future<String> createPage(SideKind side) => _app.createPage(side: side);

  @override
  Future<List<BinEntry>> bin() => _app.bin();

  @override
  Stream<AppEvent> get events => _app.events();

  @override
  void foreground() => _app.foreground();
}

// Words for a failed call: app-core's own, else a plain fallback.
String failureWords(Object error) =>
    error is BridgeError ? error.message : 'Something went wrong. Try again.';
