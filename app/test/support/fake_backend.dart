// An in-memory app-core for widget tests: a small Local tree, pages of one paragraph each,
// and title search.
import 'dart:async';

import 'package:cortexmd/src/core/backend.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/page.dart';
import 'package:cortexmd/src/rust/api/tree.dart';

TreeRow row(String path, String title, {int depth = 0, int descendants = 0}) =>
    TreeRow(key: path, path: path, title: title, depth: depth, descendants: descendants);

Block paragraph(String text) => Block(
  kind: BlockKind.paragraph,
  spans: [
    Span(
      text: text,
      bold: false,
      italic: false,
      strike: false,
      underline: false,
      code: false,
      math: false,
    ),
  ],
  level: 0,
  number: 0,
  checked: false,
  language: '',
  cells: const [],
  header: false,
  indent: 0,
  rails: const [],
);

final localRows = [
  row('Projects.md', 'Projects', descendants: 2),
  row('Projects/Native app.md', 'Native app', depth: 1),
  row('Projects/Editor spike.md', 'Editor spike', depth: 1),
  row('Journal.md', 'Journal'),
  row('Reading list.md', 'Reading list'),
];

class FakeBackend implements Backend {
  FakeBackend() : rows = [...localRows];

  final List<TreeRow> rows;
  final eventSink = StreamController<AppEvent>.broadcast();
  var created = 0;
  var binned = <BinEntry>[];

  @override
  Future<List<SideTree>> pageTrees() async => [SideTree(side: SideKind.local, rows: rows)];

  @override
  Future<PageDoc> readPage(String path) async {
    final found = rows.where((row) => row.path == path).firstOrNull;
    if (found == null) {
      throw const BridgeError(code: 'NOT_FOUND', message: 'That page isn’t there any more.');
    }
    return PageDoc(path: path, title: found.title, blocks: [paragraph('Body of ${found.title}.')]);
  }

  @override
  Future<List<SearchHit>> search(String query) async => [
    for (final row in rows)
      if (row.title.toLowerCase().contains(query.toLowerCase()))
        SearchHit(path: row.path!, title: row.title, snippet: 'Body of ${row.title}.'),
  ];

  @override
  Future<String> createPage(SideKind side) async {
    created++;
    final path = 'Untitled $created.md';
    rows.insert(0, row(path, 'Untitled'));
    return path;
  }

  @override
  Future<List<BinEntry>> bin() async => binned;

  @override
  Stream<AppEvent> get events => eventSink.stream;

  @override
  void foreground() {}
}
