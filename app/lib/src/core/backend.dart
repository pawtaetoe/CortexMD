// What the window asks of app-core. The app talks to `RustBackend`; widget tests give the
// shell an in-memory one. Sides are named as app-core's commands take them: `local`,
// `server`, `space:<slug>` or `shared:<root-slug>`.
import '../editor/markdown_codec.dart';
import '../rust/api/app.dart';
import '../rust/api/page.dart';
import '../rust/api/page.dart' as rust_page show docOf, markdownOf;
import '../rust/api/settings.dart';
import '../rust/api/tree.dart';
import 'device_store.dart';

abstract interface class Backend implements MarkdownCodec {
  // What the window keeps on this device.
  DeviceStore get device;

  // The open vault's folder, which keys what is kept per vault; null with none open.
  Future<String?> vaultRoot();

  // Server, Shared with me and the spaces while a server is open, then Local.
  Future<List<SideTree>> pageTrees();

  Future<PageDoc> readPage(String path);

  // Saves `body` over `base`, merging writes made since (docs/03 §2).
  Future<SaveOutcome> savePage(String path, NoteBase base, String body);

  Future<List<SearchHit>> search(String query);

  // A new Untitled page at the top of `side`; its path.
  Future<String> createPage(String side);

  // Today's inbox page, made when new; its path.
  Future<String> openToday();

  // Moves `path` inside `parent`, or to the top level of `side` (its own when null).
  Future<PageMoves> movePage(String path, {String? parent, String? side});

  Future<void> binPage(String path);

  Future<List<BinEntry>> bin(String side);

  // Puts a Bin item back; the page's path.
  Future<String> restoreBinned(String side, int id);

  Future<void> forgetBinned(String side, int id);

  Future<List<PageVersion>> history(String path);

  Future<void> restoreVersion(String path, String hash);

  Future<ServerState> serverState();

  Future<ServerState> setServer({required bool enabled, String? url});

  Future<ServerState> pairServer(String code, String deviceName);

  Future<Account> account();

  Future<List<DeviceEntry>> devices();

  // Revoking this device signs out here; the server settings after, else null.
  Future<ServerState?> revokeDevice(String deviceId);

  Future<List<AgentTokenEntry>> agentTokens();

  Future<NewAgentToken> createAgentToken(String name);

  Future<void> revokeAgentToken(String id);

  String get appVersion;

  // app-core's events (`vault-changed`, `sync-status`, ...), listened to once.
  Stream<AppEvent> get events;

  // Coming back to the window catches up with the server and GitHub.
  void foreground();
}

// app-core through flutter_rust_bridge.
class RustBackend implements Backend {
  RustBackend(this._app, this.device);

  final CortexApp _app;

  @override
  final DeviceStore device;

  @override
  Future<String?> vaultRoot() => _app.vaultRoot();

  @override
  Future<List<SideTree>> pageTrees() => _app.pageTrees();

  @override
  Future<PageDoc> readPage(String path) => _app.readPage(path: path);

  @override
  Future<SaveOutcome> savePage(String path, NoteBase base, String body) =>
      _app.savePage(path: path, base: base, body: body);

  @override
  String markdownOf(String docJson) => rust_page.markdownOf(docJson: docJson);

  @override
  String docOf(String markdown) => rust_page.docOf(markdown: markdown);

  @override
  Future<List<SearchHit>> search(String query) => _app.search(query: query);

  @override
  Future<String> createPage(String side) => _app.createPage(side: side);

  @override
  Future<String> openToday() => _app.openToday();

  @override
  Future<PageMoves> movePage(String path, {String? parent, String? side}) =>
      _app.movePage(path: path, parent: parent, side: side);

  @override
  Future<void> binPage(String path) => _app.binPage(path: path);

  @override
  Future<List<BinEntry>> bin(String side) => _app.bin(side: side);

  @override
  Future<String> restoreBinned(String side, int id) => _app.restoreBinned(side: side, id: id);

  @override
  Future<void> forgetBinned(String side, int id) => _app.forgetBinned(side: side, id: id);

  @override
  Future<List<PageVersion>> history(String path) => _app.history(path: path);

  @override
  Future<void> restoreVersion(String path, String hash) =>
      _app.restoreVersion(path: path, hash: hash);

  @override
  Future<ServerState> serverState() => _app.serverState();

  @override
  Future<ServerState> setServer({required bool enabled, String? url}) =>
      _app.setServer(enabled: enabled, url: url);

  @override
  Future<ServerState> pairServer(String code, String deviceName) =>
      _app.pairServer(code: code, deviceName: deviceName);

  @override
  Future<Account> account() => _app.account();

  @override
  Future<List<DeviceEntry>> devices() => _app.devices();

  @override
  Future<ServerState?> revokeDevice(String deviceId) => _app.revokeDevice(deviceId: deviceId);

  @override
  Future<List<AgentTokenEntry>> agentTokens() => _app.agentTokens();

  @override
  Future<NewAgentToken> createAgentToken(String name) => _app.createAgentToken(name: name);

  @override
  Future<void> revokeAgentToken(String id) => _app.revokeAgentToken(id: id);

  @override
  String get appVersion => _app.appVersion();

  @override
  Stream<AppEvent> get events => _app.events();

  @override
  void foreground() => _app.foreground();
}

// Words for a failed call: app-core's own, else a plain fallback.
String failureWords(Object error) =>
    error is BridgeError ? error.message : 'Something went wrong. Try again.';
