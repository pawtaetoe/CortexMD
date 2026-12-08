// An in-memory app-core for widget tests: Local pages (and Server ones once paired) of one
// paragraph each, title search, moves, the Bins, history, the server settings, and saves
// kept in `saved`. md-codec is not loaded here, so "Markdown" is the document's JSON
// itself: tests see exactly what the editor sent.
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/core/backend.dart';
import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/page.dart';
import 'package:cortexmd/src/rust/api/settings.dart';
import 'package:cortexmd/src/rust/api/tree.dart';
import 'package:cortexmd/src/state/page_paths.dart';

TreeRow row(String path, String title, {int depth = 0, int descendants = 0}) => TreeRow(
  key: path.replaceFirst(RegExp(r'\.md$'), ''),
  path: path,
  title: title,
  depth: depth,
  descendants: descendants,
);

// A Tiptap document of one paragraph per text.
String docJson(List<String> paragraphs) => jsonEncode({
  'type': 'doc',
  'content': [
    for (final text in paragraphs)
      {
        'type': 'paragraph',
        'content': [
          {'type': 'text', 'text': text},
        ],
      },
  ],
});

SideTree tree(String id, SideKind kind, String name, List<TreeRow> rows) =>
    SideTree(id: id, kind: kind, name: name, archived: false, writable: true, rows: rows);

const localPages = {
  'Projects.md': 'Projects',
  'Projects/Native app.md': 'Native app',
  'Projects/Editor spike.md': 'Editor spike',
  'Journal.md': 'Journal',
  'Reading list.md': 'Reading list',
};

const serverPages = {'server:Team notes.md': 'Team notes', 'server:Roadmap.md': 'Roadmap'};

String _prefix(String side) => side == 'server' ? 'server:' : '';

String _key(String path) => path.replaceFirst(RegExp(r'\.md$'), '');

// A side's pages as tree rows: parents before their sub-pages, siblings by path.
List<TreeRow> rowsOf(Map<String, String> pages, String prefix) {
  final keys = [for (final path in pages.keys) _key(path)]
    ..sort((a, b) => a.replaceAll('/', '\u0000').compareTo(b.replaceAll('/', '\u0000')));
  return [
    for (final key in keys)
      row(
        '$key.md',
        pages['$key.md']!,
        depth: '/'.allMatches(key.substring(prefix.length)).length,
        descendants: keys.where((other) => other.startsWith('$key/')).length,
      ),
  ];
}

class FakeBackend implements Backend {
  FakeBackend({this.paired = false, DeviceStore? device, Map<String, String>? bodies})
    : device = device ?? MemoryDeviceStore(),
      bodies = bodies ?? {},
      pages = {
        'local': {...localPages},
        if (paired) 'server': {...serverPages},
      };

  // Page bodies as documents, by path; one paragraph "Body of <title>." otherwise.
  final Map<String, String> bodies;
  // Bodies saved, in order.
  final saved = <String>[];

  @override
  final DeviceStore device;
  bool paired;
  // Each side's pages, path to title.
  final Map<String, Map<String, String>> pages;
  final eventSink = StreamController<AppEvent>.broadcast();
  var created = 0;
  final binned = <String, List<BinEntry>>{};
  var _nextBinId = 1;
  final versions = <String, List<PageVersion>>{};
  final restoredVersions = <(String, String)>[];
  final tokens = <AgentTokenEntry>[];
  late var serverUrl = paired ? 'https://cortex.example.com' : '';

  Map<String, String> _side(String side) =>
      pages[side] ?? (throw const BridgeError(code: 'PATH_INVALID', message: 'No such side.'));

  String? _titleOf(String path) => pages[sideOf(path)]?[path];

  @override
  Future<String?> vaultRoot() async => '/vault';

  @override
  Future<List<SideTree>> pageTrees() async => [
    if (pages.containsKey('server'))
      tree('server', SideKind.server, 'Server', rowsOf(pages['server']!, 'server:')),
    tree('local', SideKind.local, 'Local', rowsOf(pages['local']!, '')),
  ];

  @override
  Future<PageDoc> readPage(String path) async {
    final title = _titleOf(path);
    if (title == null) {
      throw const BridgeError(code: 'NOT_FOUND', message: 'That page isn’t there any more.');
    }
    final doc = bodies[path] ?? docJson(['Body of $title.']);
    return PageDoc(
      path: path,
      title: title,
      note: NoteBase(frontmatter: '', body: doc, review: '', rev: 'rev-0'),
      docJson: doc,
    );
  }

  @override
  Future<SaveOutcome> savePage(String path, NoteBase base, String body) async {
    saved.add(body);
    return SaveOutcome(
      status: SaveStatus.saved,
      note: NoteBase(
        frontmatter: base.frontmatter,
        body: body,
        review: '',
        rev: 'rev-${saved.length}',
      ),
    );
  }

  @override
  String markdownOf(String docJson) => docJson;

  @override
  String docOf(String markdown) => markdown;

  @override
  Future<List<SearchHit>> search(String query) async => [
    for (final side in pages.values)
      for (final MapEntry(key: path, value: title) in side.entries)
        if (title.toLowerCase().contains(query.toLowerCase()))
          SearchHit(path: path, title: title, snippet: 'Body of $title.'),
  ];

  @override
  Future<String> createPage(String side) async {
    created++;
    final path = '${_prefix(side)}Untitled $created.md';
    _side(side)[path] = 'Untitled';
    return path;
  }

  @override
  Future<String> openToday() async {
    const path = 'Inbox/2026-12-08.md';
    pages['local']!.putIfAbsent('Inbox.md', () => 'Inbox');
    pages['local']!.putIfAbsent(path, () => '2026-12-08');
    return path;
  }

  @override
  Future<PageMoves> movePage(String path, {String? parent, String? side}) async {
    final from = sideOf(path);
    final to = parent != null ? sideOf(parent) : side ?? from;
    final name = _key(path).split('/').last.replaceFirst(RegExp(r'^server:'), '');
    final base = parent != null ? '${_key(parent)}/$name' : '${_prefix(to)}$name';
    final source = _side(from);
    final moves = [
      for (final old in source.keys.where((each) => isWithin(each, path)))
        MovedPage(from: old, to: '$base${_key(old).substring(_key(path).length)}.md'),
    ];
    final titles = {for (final move in moves) move.to: source[move.from]!};
    if (from == to) {
      for (final move in moves) {
        source.remove(move.from);
      }
    } else {
      await binPage(path);
    }
    _side(to).addAll(titles);
    return PageMoves(moves: moves);
  }

  @override
  Future<void> binPage(String path) async {
    final side = _side(sideOf(path));
    final inside = side.keys.where((each) => isWithin(each, path)).toList();
    final kept = {for (final each in inside) each: side.remove(each)!};
    binned
        .putIfAbsent(sideOf(path), () => [])
        .insert(
          0,
          _BinItem(
            id: _nextBinId++,
            path: path,
            title: kept[path] ?? 'Untitled',
            subPages: inside.length - 1,
            binnedAt: 1765180800,
            pages: kept,
          ),
        );
  }

  @override
  Future<List<BinEntry>> bin(String side) async => [...?binned[side]];

  @override
  Future<String> restoreBinned(String side, int id) async {
    final list = binned[side] ?? [];
    final item = list.firstWhere((each) => each.id == id) as _BinItem;
    list.remove(item);
    _side(side).addAll(item.pages);
    return item.path;
  }

  @override
  Future<void> forgetBinned(String side, int id) async =>
      binned[side]?.removeWhere((each) => each.id == id);

  @override
  Future<List<PageVersion>> history(String path) async => [...?versions[path]];

  @override
  Future<void> restoreVersion(String path, String hash) async => restoredVersions.add((path, hash));

  ServerState get _server => ServerState(
    enabled: paired || serverUrl.isNotEmpty,
    url: serverUrl,
    user: paired ? 'ada' : null,
    deviceId: paired ? 'this-device' : null,
    active: paired,
    tokenSaved: paired,
  );

  @override
  Future<ServerState> serverState() async => _server;

  @override
  Future<ServerState> setServer({required bool enabled, String? url}) async {
    serverUrl = enabled ? url ?? serverUrl : '';
    return _server;
  }

  @override
  Future<ServerState> pairServer(String code, String deviceName) async {
    if (code != 'ABCD-1234') {
      throw const BridgeError(code: 'PAIRING', message: 'That pairing code isn’t valid.');
    }
    paired = true;
    pages['server'] = {...serverPages};
    return _server;
  }

  @override
  Future<Account> account() async =>
      const Account(name: 'Ada', email: 'ada@example.com', admin: true, guest: false);

  @override
  Future<List<DeviceEntry>> devices() async => [
    const DeviceEntry(
      deviceId: 'this-device',
      name: 'Laptop',
      createdAt: 1765180800,
      current: true,
    ),
    const DeviceEntry(
      deviceId: 'phone',
      name: 'Phone',
      createdAt: 1765180800,
      lastSeenAt: 1765267200,
      current: false,
    ),
  ];

  @override
  Future<ServerState?> revokeDevice(String deviceId) async {
    if (deviceId != 'this-device') return null;
    paired = false;
    pages.remove('server');
    return _server;
  }

  @override
  Future<List<AgentTokenEntry>> agentTokens() async => [...tokens];

  @override
  Future<NewAgentToken> createAgentToken(String name) async {
    final id = 'token-${tokens.length + 1}';
    tokens.add(AgentTokenEntry(id: id, name: name, createdAt: 1765180800));
    return NewAgentToken(id: id, name: name, token: 'cmd_agent_secret_$id');
  }

  @override
  Future<void> revokeAgentToken(String id) async => tokens.removeWhere((each) => each.id == id);

  @override
  String get appVersion => '0.0.0-test';

  @override
  Stream<AppEvent> get events => eventSink.stream;

  @override
  void foreground() {}
}

// A Bin item that remembers what it held, to put back.
class _BinItem extends BinEntry {
  const _BinItem({
    required super.id,
    required super.path,
    required super.title,
    required super.subPages,
    required super.binnedAt,
    required this.pages,
  });

  final Map<String, String> pages;
}
