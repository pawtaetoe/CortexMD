// An in-memory app-core for widget tests: Local pages (and Server ones once paired) of one
// paragraph each, title search, moves, the Bins, history, the server settings, and saves
// kept in `saved`. md-codec is not loaded here, so "Markdown" is the document's JSON
// itself: tests see exactly what the editor sent.
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/core/backend.dart';
import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/editor/web_image_source.dart';
import 'package:cortexmd/src/rust/api/agents.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/files.dart';
import 'package:cortexmd/src/rust/api/import.dart';
import 'package:cortexmd/src/rust/api/math.dart';
import 'package:cortexmd/src/rust/api/page.dart';
import 'package:cortexmd/src/rust/api/page_links.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/rust/api/saved_views.dart';
import 'package:cortexmd/src/rust/api/settings.dart';
import 'package:cortexmd/src/rust/api/share.dart';
import 'package:cortexmd/src/rust/api/sharing.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/rust/api/tasks.dart';
import 'package:cortexmd/src/rust/api/tree.dart';
import 'package:cortexmd/src/rust/api/vaults.dart';
import 'package:cortexmd/src/rust/api/views.dart';
import 'package:cortexmd/src/state/page_paths.dart';

import 'fake_github.dart';
import 'fake_spell.dart';
import 'fake_updates.dart';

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

// A task line as the index lists it.
TaskItem taskItem(
  String path,
  String title,
  String text, {
  int line = 1,
  String rev = 'r1',
  bool done = false,
  String? due,
  List<String> tags = const [],
  String? priority,
}) => TaskItem(
  path: path,
  title: title,
  rev: rev,
  line: line,
  text: text,
  done: done,
  due: due,
  priority: priority,
  tags: tags,
);

// Tasks over the sample pages, due around `today`, for screenshots and the Tasks view's tests.
List<TaskItem> sampleTasks([String? today]) {
  final day = today ?? todayDay();
  return [
    taskItem(
      'Projects/Native app.md',
      'Native app',
      'Send the beta build to Sam',
      line: 4,
      due: addDays(day, -2),
      priority: 'high',
    ),
    taskItem('Journal.md', 'Journal', 'Call Mum about the weekend', line: 6, due: day),
    taskItem(
      'Projects/Editor spike.md',
      'Editor spike',
      'Try the table drag handles #editor',
      line: 9,
      due: day,
      tags: const ['editor'],
    ),
    taskItem(
      'Reading list.md',
      'Reading list',
      'Finish Middlemarch',
      line: 3,
      due: addDays(day, 1),
    ),
    taskItem(
      'Projects.md',
      'Projects',
      'Plan the garden beds #home',
      line: 12,
      due: addDays(day, 20),
      tags: const ['home'],
    ),
    taskItem('Journal.md', 'Journal', 'Fix the bookshelf #home', line: 8, tags: const ['home']),
    taskItem('Projects.md', 'Projects', 'Write the release notes', line: 14, priority: 'low'),
  ];
}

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

// The password the fake server takes.
const fakePassword = 'violet kettle orbit';

String _prefix(String side) => side == 'server' ? 'server:' : '';

String _key(String path) => path.replaceFirst(RegExp(r'\.md$'), '');

// A side's pages as tree rows: parents before their sub-pages, siblings by path; conflict
// copies (`conflicts`, copy to original) marked.
List<TreeRow> rowsOf(
  Map<String, String> pages,
  String prefix, [
  Map<String, String?> conflicts = const {},
]) {
  final keys = [for (final path in pages.keys) _key(path)]
    ..sort((a, b) => a.replaceAll('/', '\u0000').compareTo(b.replaceAll('/', '\u0000')));
  return [
    for (final key in keys)
      TreeRow(
        key: key,
        path: '$key.md',
        title: pages['$key.md']!,
        depth: '/'.allMatches(key.substring(prefix.length)).length,
        descendants: keys.where((other) => other.startsWith('$key/')).length,
        conflict: conflicts.containsKey('$key.md')
            ? ConflictCopy(original: conflicts['$key.md'])
            : null,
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
  // Bodies saved, in order, and the frontmatter saved with each.
  final saved = <String>[];
  final savedFrontmatter = <String>[];
  // Embeddable files, by `src`.
  final attachments = <String, Attachment>{};

  // What web images give, by address: the picture, a WebImageProblem, or a completer for one.
  final webPictures = <String, Object>{};
  // Every address asked of a website, in order, and how many pages opened a way to ask.
  final webRequests = <String>[];
  var webSources = 0;

  @override
  WebImageSource webImages() => _FakeImageSource(this);

  @override
  final DeviceStore device;

  @override
  late final FakeGitHub github = FakeGitHub(onNote: (path, title) => pages['local']![path] = title);

  @override
  final FakeRepoAdmin repoAdmin = FakeRepoAdmin();

  @override
  late final FakePeople people = FakePeople(
    onJoined: (server) => _changeOrAsk(() {
      serverUrl = server;
      paired = true;
      pages['server'] = {...serverPages};
    }),
  );

  @override
  final FakeSpellCalls spell = FakeSpellCalls();

  @override
  final FakeUpdateCalls updates = FakeUpdateCalls();

  // Holds a Notion import until completed, to see its progress.
  Completer<void>? importGate;
  final imported = <String>[];

  @override
  Future<NotionImportDone> importNotion(String zip) async {
    imported.add(zip);
    await importGate?.future;
    pages['local']!['Notion import.md'] = 'Notion import';
    return const NotionImportDone(
      page: 'Notion import.md',
      pages: 340,
      unresolved: 2,
      unsupported: 1,
      leftOut: 0,
    );
  }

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

  // What the open vault's notices say; told once, as the bridge does.
  var network = false;
  FallbackVault? fallback;
  var renamed = <RenamedPage>[];
  var tooLong = <String>[];
  var keptNames = <KeptName>[];

  @override
  Future<VaultFacts> vaultFacts() async {
    final facts = VaultFacts(
      root: '/vault',
      readOnly: readOnly,
      network: network,
      fallback: fallback,
      renamed: renamed,
      tooLong: tooLong,
      kept: keptNames,
    );
    renamed = [];
    tooLong = [];
    keptNames = [];
    return facts;
  }

  @override
  Future<List<SideTree>> pageTrees() async => [
    if (pages.containsKey('server'))
      tree('server', SideKind.server, 'Synced', rowsOf(pages['server']!, 'server:')),
    for (final space in spaceList)
      SideTree(
        id: 'space:${space.slug}',
        kind: SideKind.space,
        name: space.name,
        badge: space.role,
        archived: space.archived,
        writable: space.role != 'viewer',
        rows: rowsOf(pages['space:${space.slug}'] ?? const {}, 'space:${space.slug}:'),
      ),
    for (final MapEntry(key: id, value: writable) in sharedRoots.entries)
      SideTree(
        id: id,
        kind: SideKind.shared,
        name: 'Shared',
        archived: false,
        writable: writable,
        rows: rowsOf(pages[id] ?? const {}, '$id:'),
      ),
    tree('local', SideKind.local, 'This device', rowsOf(pages['local']!, '', conflicts)),
  ];

  // Local conflict copies, copy to the note it was kept from (null once gone).
  final conflicts = <String, String?>{};
  // What compareNotes answers; a failure fails the next compare or keep.
  List<List<DiffLine>> compared = const [
    [
      DiffLine(kind: 'same', text: 'Plans for the week'),
      DiffLine(kind: 'removed', text: 'Ship the calendar'),
      DiffLine(kind: 'added', text: 'Ship the calendar and the share dialog'),
    ],
  ];
  final conflictFailures = <BridgeError>[];
  // Keeps, as (side, note, copy, note rev, copy rev).
  final kept = <(String, String, String, String, String)>[];

  void _conflictMaybeFails() {
    if (conflictFailures.isNotEmpty) throw conflictFailures.removeAt(0);
  }

  @override
  Future<List<List<DiffLine>>> compareNotes(String path, String copy) async {
    _conflictMaybeFails();
    return compared;
  }

  @override
  Future<PageDoc> keepCopy(String path, String rev, String copy, String copyRev) async {
    await changeGate?.future;
    _conflictMaybeFails();
    kept.add(('mine', path, copy, rev, copyRev));
    bodies[path] = (await readPage(copy)).docJson;
    await binPage(copy);
    conflicts.remove(copy);
    final page = await readPage(path);
    return PageDoc(
      path: path,
      title: page.title,
      note: NoteBase(
        frontmatter: page.note.frontmatter,
        body: page.note.body,
        review: page.note.review,
        rev: 'rev-kept',
        properties: page.note.properties,
      ),
      docJson: page.docJson,
    );
  }

  @override
  Future<void> keepTheirs(String path, String rev, String copy, String copyRev) async {
    _conflictMaybeFails();
    kept.add(('theirs', path, copy, rev, copyRev));
    await binPage(copy);
    conflicts.remove(copy);
  }

  // Pages shared with the user, by side (`shared:<slug>`), and whether they take changes.
  final sharedRoots = <String, bool>{};

  @override
  Future<PageDoc> readPage(String path) async {
    final title = _titleOf(path);
    if (title == null) {
      throw const BridgeError(code: 'NOT_FOUND', message: 'That page isn’t there any more.');
    }
    final doc = bodies[path] ?? docJson(['Body of $title.']);
    final json = jsonEncode({'title': title, ...?properties[path]});
    return PageDoc(
      path: path,
      title: title,
      note: NoteBase(
        frontmatter: '---\n$json\n---\n',
        body: doc,
        review: reviews[path] ?? '',
        rev: revs[path] ?? 'rev-0',
        properties: json,
      ),
      docJson: doc,
    );
  }

  // Revs of pages changed elsewhere, by path.
  final revs = <String, String>{};

  // Errors the next saves throw, in order; then copies the next saves overlap into; then what
  // the next saves merge to, as document JSON.
  final saveFailures = <BridgeError>[];
  final saveConflicts = <String>[];
  final saveMerges = <String>[];
  // Fails every save until cleared, as a full disk does; `saveGate` holds saves until completed.
  BridgeError? saveFails;
  Completer<void>? saveGate;
  // Every save asked for, as (path, base rev), and the base revs of those that went through.
  final saveTries = <(String, String)>[];
  final savedOver = <String>[];

  @override
  Future<SaveOutcome> savePage(String path, NoteBase base, String frontmatter, String body) async {
    saveTries.add((path, base.rev));
    await saveGate?.future;
    if (saveFails case final fails?) throw fails;
    if (saveFailures.isNotEmpty) throw saveFailures.removeAt(0);
    if (_titleOf(path) == null) {
      // The page has gone, so the whole text goes to a copy beside where it was.
      final copy = '${_key(path)}.conflict-1.md';
      _side(sideOf(path))[copy] = 'Copy of ${_key(path)}';
      bodies[copy] = body;
      return SaveOutcome(status: SaveStatus.deleted, copy: copy);
    }
    if (saveConflicts.isNotEmpty) {
      // The edits go to a copy beside the note, which stays as it was.
      final copy = saveConflicts.removeAt(0);
      _side(sideOf(path))[copy] = _titleOf(path) ?? 'Untitled';
      conflicts[copy] = path;
      bodies[copy] = body;
      final page = await readPage(path);
      return SaveOutcome(
        status: SaveStatus.conflict,
        note: page.note,
        docJson: page.docJson,
        copy: copy,
      );
    }
    saved.add(body);
    savedFrontmatter.add(frontmatter);
    savedOver.add(base.rev);
    if (saveMerges.isNotEmpty) {
      bodies[path] = saveMerges.removeAt(0);
      final page = await readPage(path);
      return SaveOutcome(status: SaveStatus.merged, note: page.note, docJson: page.docJson);
    }
    return SaveOutcome(
      status: SaveStatus.saved,
      note: NoteBase(
        frontmatter: frontmatter,
        body: body,
        review: base.review,
        rev: 'rev-${saved.length}',
        properties: _jsonIn(frontmatter),
      ),
    );
  }

  @override
  Future<String> pageMarkdown(String docJson) async => docJson;

  // Frontmatter here is the properties' JSON itself, between fences.
  String _jsonIn(String frontmatter) =>
      frontmatter.isEmpty ? '{}' : frontmatter.replaceAll(RegExp(r'^---\n|\n---\n$'), '');

  // Words app-core refuses property edits with, as for a value of the wrong shape.
  String? propertyRefusal;

  @override
  EditedProperties setProperties(String path, String frontmatter, Map<String, Object?> edits) {
    if (propertyRefusal case final refusal?) {
      throw BridgeError(code: 'FRONTMATTER_INVALID', message: refusal);
    }
    final properties = {...jsonDecode(_jsonIn(frontmatter)) as Map<String, Object?>};
    for (final MapEntry(:key, :value) in edits.entries) {
      if (value == null) {
        properties.remove(key);
      } else {
        properties[key] = value;
      }
    }
    final encoded = jsonEncode(properties);
    return EditedProperties(frontmatter: '---\n$encoded\n---\n', properties: encoded);
  }

  @override
  Future<Attachment> attachment(String page, String src) async =>
      attachments[src] ??
      (throw const BridgeError(code: 'NOT_FOUND', message: 'That file isn’t there any more.'));

  // TeX that "doesn't parse" here: anything with an unmatched brace.
  @override
  MathLayout mathLayout(String tex, {required bool display}) {
    if ('{'.allMatches(tex).length != '}'.allMatches(tex).length) {
      throw const BridgeError(code: 'MATH', message: 'Unmatched brace.');
    }
    // One filled box a little wider per character.
    final width = 0.5 * tex.length;
    return MathLayout(
      width: width,
      height: 0.7,
      depth: 0.2,
      paths: [
        MathPath(
          ops: Float32List.fromList([0, 0, 0, 1, width, 0, 1, width, 0.9, 1, 0, 0.9, 4]),
          fill: true,
        ),
      ],
    );
  }

  // Sources drawn, in order; one starting "oops" doesn't parse.
  final drawn = <String>[];

  @override
  Future<String> mermaidSvg(String source, {required bool dark}) async {
    drawn.add(source);
    if (source.startsWith('oops')) {
      throw const BridgeError(code: 'DIAGRAM', message: 'Unknown diagram type.');
    }
    final fill = dark ? '#ffffff' : '#000000';
    return '<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40">'
        '<rect width="80" height="40" fill="$fill"/></svg>';
  }

  @override
  String markdownOf(String docJson) => docJson;

  // What `docOf` reads Markdown as, where it isn't plain words or a document already.
  final docs = <String, Map<String, Object?>>{};
  // The Markdown read, in order.
  final docReads = <String>[];

  @override
  String docOf(String markdown) {
    docReads.add(markdown);
    if (markdown.startsWith('{')) return markdown;
    return jsonEncode(
      docs[markdown] ??
          {
            'type': 'doc',
            'content': [
              if (markdown.isNotEmpty)
                {
                  'type': 'paragraph',
                  'content': [
                    {'type': 'text', 'text': markdown},
                  ],
                },
            ],
          },
    );
  }

  @override
  Future<List<SearchHit>> search(String query) async {
    searches.add(query);
    if (searchFails) throw BridgeError(code: 'UNREACHABLE', message: 'The server is unreachable.');
    return [
      for (final side in pages.values)
        for (final MapEntry(key: path, value: title) in side.entries)
          if ('$title Body of $title.'.toLowerCase().contains(query.toLowerCase()))
            SearchHit(path: path, title: title, snippet: 'Body of $title.'),
    ];
  }

  // The queries searched, in order; and whether a search fails.
  final searches = <String>[];
  var searchFails = false;

  @override
  Future<String> createPage(String side) async {
    _maybeFail();
    created++;
    final path = '${_prefix(side)}Untitled $created.md';
    _side(side)[path] = 'Untitled';
    return path;
  }

  @override
  Future<String> createSubPage(String parent) async {
    created++;
    final path = '${_key(parent)}/Untitled $created.md';
    _side(sideOf(parent))[path] = 'Untitled';
    return path;
  }

  @override
  Future<String> duplicatePage(String path) async {
    final side = _side(sideOf(path));
    final copy = '${_key(path)}-copy';
    final inside = side.keys.where((each) => isWithin(each, path)).toList();
    for (final each in inside) {
      final title = side[each]!;
      side['$copy${_key(each).substring(_key(path).length)}.md'] = each == path
          ? '$title (copy)'
          : title;
    }
    return '$copy.md';
  }

  @override
  Future<String> openToday() async {
    const path = 'Inbox/2026-12-08.md';
    pages['local']!.putIfAbsent('Inbox.md', () => 'Inbox');
    pages['local']!.putIfAbsent(path, () => '2026-12-08');
    return path;
  }

  // Quick captures in order; `captureFails` refuses the next one, `captureGate` holds it.
  final captures = <String>[];
  String? captureFails;
  Completer<void>? captureGate;

  @override
  Future<String> capture(String text) async {
    await captureGate?.future;
    final refused = captureFails;
    if (refused != null) {
      captureFails = null;
      throw BridgeError(code: 'IO', message: refused);
    }
    if (text.trim().isEmpty) {
      throw const BridgeError(code: 'PATH_INVALID', message: 'Type something to capture first.');
    }
    captures.add(text);
    return openToday();
  }

  // A vault made by a newer CortexMD opens read-only.
  var readOnly = false;

  // 9 December 2026, 14:30 UTC.
  static const edited = 1796826600;

  @override
  Future<PageFacts> pageInfo(String path) async {
    final title =
        _titleOf(path) ??
        (throw const BridgeError(code: 'NOT_FOUND', message: 'That page isn’t there any more.'));
    return PageFacts(modified: edited, words: 'Body of $title.'.split(' ').length);
  }

  // Templates used, as (template, title); a title "fail" is refused.
  final fromTemplates = <(String, String)>[];

  @override
  Future<String> newFromTemplate(String template, String title) async {
    await changeGate?.future;
    if (title == 'fail') {
      throw const BridgeError(code: 'UNREACHABLE', message: 'The server is unreachable.');
    }
    fromTemplates.add((template, title));
    final name = title.trim().isEmpty ? 'Untitled' : title.trim();
    final path = '${_prefix(sideOf(template))}$name.md';
    _side(sideOf(template))[path] = name;
    return path;
  }

  // Covers set, by path: the stored name.
  final covers = <String, String>{};

  @override
  Future<PageDoc> setCover(String path, String rev, String? name, Uint8List bytes) async {
    final stored = 'cover${covers.length + 1}.${name?.split('.').last ?? 'png'}';
    covers[path] = stored;
    (properties[path] ??= {})['cover'] = stored;
    return readPage(path);
  }

  // Text shared in from other apps, as (page, text).
  final sharedIn = <(String, String)>[];
  // Set to hold shareInto, createCalendar, createSpace, transferSpace, newFromTemplate, addTask,
  // openKnownVault and keepCopy back until it completes.
  Completer<void>? changeGate;

  @override
  Future<SharedPage> shareInto({
    String? page,
    required String side,
    required String title,
    required String text,
    String? subject,
  }) async {
    await changeGate?.future;
    var path = page;
    if (path == null) {
      created++;
      path = '${_prefix(side)}$title.md';
      _side(side)[path] = title;
    } else if (_titleOf(path) == null) {
      throw const BridgeError(code: 'NOT_FOUND', message: 'That page isn’t there any more.');
    }
    sharedIn.add((path, text));
    return SharedPage(path: path, rev: 'rev-shared-${sharedIn.length}');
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

  // Holds a read until completed, and refuses it, each while set, by name: bin, history,
  // calendar, viewRows or members.
  final readGates = <String, Completer<void>>{};
  final readFailures = <String, BridgeError>{};

  Future<void> _reading(String name) async {
    await readGates[name]?.future;
    if (readFailures[name] case final failure?) throw failure;
  }

  @override
  Future<List<BinEntry>> bin(String side) async {
    await _reading('bin');
    return [...?binned[side]];
  }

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

  // Pages linking to each page; pages naming each without a link, in the index's order.
  final linking = <String, List<LinkingPage>>{};
  final mentioning = <String, List<MentioningPage>>{};
  // Pages whose mentions Link all leaves, as a link there would be text.
  final unlinkable = <String>{};
  // Link it and Link all, as (page, rev, start, target) and targets; pages undone.
  final linkedMentions = <(String, String, int, String)>[];
  final linkedAll = <String>[];
  final undoneLinks = <LinkedChange>[];
  // Reads of Linked from and of Mentioned in, by page.
  final linkReads = <String>[];
  // Mentioning pages one list holds.
  var mentionPageSize = 20;

  @override
  Future<List<LinkingPage>> linkedFrom(String path) async {
    linkReads.add(path);
    return [...?linking[path]];
  }

  @override
  Future<MentionList> mentions(String path, {int from = 0}) async {
    final all = mentioning[path] ?? const [];
    final end = (from + mentionPageSize).clamp(0, all.length);
    return MentionList(pages: all.sublist(from, end), next: end < all.length ? end : null);
  }

  @override
  Future<int> mentioningPageCount(String path) async => mentioning[path]?.length ?? 0;

  @override
  Future<LinkedChange> linkMention(String page, String rev, int start, String target) async {
    _maybeFail();
    linkedMentions.add((page, rev, start, target));
    final pages = mentioning[target] ?? [];
    final at = pages.indexWhere((each) => each.path == page);
    if (at >= 0) {
      final old = pages[at];
      final left = old.mentions.where((mention) => mention.start != start).toList();
      if (left.isEmpty) {
        pages.removeAt(at);
      } else {
        pages[at] = MentioningPage(
          path: old.path,
          title: old.title,
          rev: '$rev+',
          mentions: left,
          more: old.more,
        );
      }
    }
    return LinkedChange(path: page, before: rev, after: '$rev+');
  }

  @override
  Future<List<LinkedChange>> linkAllMentions(String target) async {
    _maybeFail();
    linkedAll.add(target);
    final pages = mentioning.remove(target) ?? const [];
    final left = pages.where((page) => unlinkable.contains(page.path)).toList();
    if (left.isNotEmpty) mentioning[target] = left;
    return [
      for (final page in pages.where((page) => !left.contains(page)))
        LinkedChange(path: page.path, before: page.rev, after: '${page.rev}+'),
    ];
  }

  @override
  Future<void> undoLinks(List<LinkedChange> pages) async => undoneLinks.addAll(pages);

  // What each page embed shows, by `src`; a missing page otherwise. Reads, as (page, src).
  final embeds = <String, PageEmbed>{};
  final embedReads = <(String, String)>[];
  final namedPages = <String>[];

  // A page embed here names no file extension, or names a heading.
  @override
  bool embedsPage(String src) => src.contains('#') || !RegExp(r'\.[A-Za-z0-9]{1,8}$').hasMatch(src);

  @override
  Future<PageEmbed> pageEmbed(String page, String src, List<String> above) async {
    embedReads.add((page, src));
    final path = '${src.split('#').first}.md';
    if (above.contains(path)) {
      return PageEmbed(state: EmbedState.loop, path: '', title: _key(path));
    }
    if (above.length > 2) {
      return const PageEmbed(state: EmbedState.tooDeep, path: '', title: '');
    }
    return embeds[src] ?? PageEmbed(state: EmbedState.missing, path: path, title: _key(path));
  }

  @override
  Future<String> createNamedPage(String path) async {
    namedPages.add(path);
    _side(sideOf(path))[path] = _key(path).split('/').last;
    return path;
  }

  @override
  Future<String> createTitledSubPage(String parent, String title) async {
    final path = await subPagePath(parent, title);
    _side(sideOf(parent))[path] = title.trim().isEmpty ? 'Untitled' : title;
    return path;
  }

  @override
  Future<String> subPagePath(String parent, String title) async =>
      '${_key(parent)}/${title.trim().isEmpty ? 'Untitled' : title.trim()}.md';

  // Blocks moved, as (path, rev, body, blocks, to, title).
  final movedBlocks = <(String, String, String, String, String, String?)>[];

  @override
  Future<PageDoc> moveBlocks(
    String path,
    String rev, {
    required String body,
    required String blocks,
    required String to,
    String? title,
  }) async {
    await fileGate?.future;
    _maybeFail();
    movedBlocks.add((path, rev, body, blocks, to, title));
    if (title != null) _side(sideOf(to))[to] = title;
    bodies[path] = body;
    return readPage(path);
  }

  @override
  Future<List<PageVersion>> history(String path) async {
    await _reading('history');
    return [...?versions[path]];
  }

  // What a version and its page differ in, by the version's hash; `compared` otherwise.
  final versionLines = <String, List<List<DiffLine>>>{};
  final comparedVersions = <(String, String)>[];
  // Holds a compare until completed, and fails the next ones.
  Completer<void>? versionGate;
  final versionFailures = <BridgeError>[];

  @override
  Future<List<List<DiffLine>>> compareVersion(String path, String hash) async {
    comparedVersions.add((path, hash));
    await versionGate?.future;
    if (versionFailures.isNotEmpty) throw versionFailures.removeAt(0);
    return versionLines[hash] ?? compared;
  }

  @override
  Future<void> restoreVersion(String path, String hash) async => restoredVersions.add((path, hash));

  // Who the fake server says this device is signed in as.
  var serverUser = 'ada';

  // The unsynced edits the next sign-in or new address leaves behind, so it waits.
  LeftEdits? leaving;
  void Function()? _waiting;
  // Each answer given to that question.
  final answers = <bool>[];

  ServerState _changeOrAsk(void Function() change) {
    if (leaving != null) {
      _waiting = change;
      return _serverState(leaving);
    }
    change();
    return _server;
  }

  @override
  Future<ServerState> leaveEdits({required bool goOn}) async {
    answers.add(goOn);
    if (goOn) _waiting!();
    _waiting = null;
    return _server;
  }

  // Each answer about pages the server no longer has.
  final removalAnswers = <({String side, int count, bool keep})>[];

  @override
  Future<void> answerRemovals({
    required String side,
    required int count,
    required bool keep,
  }) async => removalAnswers.add((side: side, count: count, keep: keep));

  ServerState get _server => _serverState(null);

  ServerState _serverState(LeftEdits? leftEdits) => ServerState(
    leftEdits: leftEdits,
    enabled: paired || serverUrl.isNotEmpty,
    url: serverUrl,
    user: paired ? serverUser : null,
    deviceId: paired ? 'this-device' : null,
    active: paired,
    signedIn: paired,
    tokenSaved: paired,
  );

  // While true, reading the server state fails as an unreachable server does.
  var serverStateFails = false;

  @override
  Future<ServerState> serverState() async {
    if (serverStateFails) {
      throw const BridgeError(code: 'UNREACHABLE', message: 'The server is unreachable.');
    }
    return _server;
  }

  // What syncStatus answers; tests change it and send a `sync-status` event.
  SyncStatus sync = const SyncStatus(reach: SyncReach.online, state: SyncState.idle);

  @override
  Future<SyncStatus> syncStatus() async => sync;

  @override
  Future<ServerState> setServer({required bool enabled, String? url}) async =>
      _changeOrAsk(() => serverUrl = enabled ? url ?? serverUrl : '');

  // Whether the fake server still needs its first admin.
  var needsAdmin = false;
  // Each sign-in or admin made: the address, email and device name, never the password.
  final signIns = <(String, String, String)>[];

  @override
  Future<bool> serverNeedsAdmin(String url) async {
    if (!url.startsWith('https://')) {
      throw const BridgeError(
        code: 'SERVER_OFFLINE',
        message: 'Couldn’t reach the server. Check the address and that the server is running.',
      );
    }
    return needsAdmin;
  }

  ServerState _signedIn(String url, String email, String deviceName) => _changeOrAsk(() {
    signIns.add((url, email, deviceName));
    serverUrl = url;
    paired = true;
    pages['server'] = {...serverPages};
  });

  @override
  Future<ServerState> signInToServer({
    required String url,
    required String email,
    required String password,
    required String deviceName,
  }) async {
    if (password != fakePassword) {
      throw const BridgeError(
        code: 'NOT_FOUND',
        message: 'That email and password don’t match. Check them and try again.',
      );
    }
    return _signedIn(url, email, deviceName);
  }

  @override
  Future<ServerState> createServerAdmin({
    required String url,
    required String name,
    required String email,
    required String password,
    required String deviceName,
  }) async {
    if (password.length < 8) {
      throw const BridgeError(
        code: 'POLICY_DENIED',
        message: 'Use at least 8 characters for the password.',
      );
    }
    needsAdmin = false;
    return _signedIn(url, email, deviceName);
  }

  @override
  Future<Account> account() async => Account(
    name: accountName,
    email: 'ada@example.com',
    admin: !guest,
    guest: guest,
    canEmail: canEmail,
  );

  // The signed-in user is a guest, who sees only what's shared with them.
  var guest = false;

  var accountName = 'Ada';
  // Names sent to the server, in order.
  final renames = <String>[];

  @override
  Future<Account> renameAccount(String name) async {
    renames.add(name);
    if (name == 'Refused') {
      throw const BridgeError(
        code: 'PATH_INVALID',
        message: 'Use up to 64 characters, on one line.',
      );
    }
    accountName = name;
    return account();
  }

  // The server can send email, so sign-in by emailed link shows.
  var canEmail = true;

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

  // Device codes made, one per Add a device.
  var deviceCodes = 0;
  // When they run out, in Unix seconds.
  var deviceCodeEnds = 1765181400;

  @override
  Future<NewDeviceCode> addDevice() async {
    deviceCodes++;
    final server = serverUrl;
    const code = 'K7QDM-2XPWB';
    return NewDeviceCode(
      link: 'cortexmd://join?server=${Uri.encodeComponent(server)}&code=$code&device=1',
      code: code,
      server: server,
      expiresAt: deviceCodeEnds,
    );
  }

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

  // Frontmatter by page path, for the calendar, the folder views and the page; the title
  // is added when a page is read.
  final properties = <String, Map<String, Object?>>{};
  final tasks = <CalendarTask>[];
  final propertyEdits = <(String, List<PropertyEdit>)>[];
  // Fails the next property edit with this message.
  String? failEdit;
  final calendarReads = <(String, String)>[];

  // A calendar page's own date makes no event; every other dated page names its nearest
  // calendar above it, as app-core does.
  List<CalendarEvent> get _events => [
    for (final MapEntry(key: path, value: props) in properties.entries)
      if (props['date'] is String && props['calendar'] != true)
        CalendarEvent(
          path: path,
          title: _titleOf(path) ?? 'Untitled',
          date: props['date']! as String,
          end: props['end'] as String? ?? props['date']! as String,
          time: props['time'] as String?,
          endTime: props['end_time'] as String?,
          calendar: _calendarOf(path),
        ),
  ]..sort((a, b) => a.date.compareTo(b.date));

  // The nearest page above `path` with `calendar: true`. Side prefixes hold no `/`, so a
  // qualified path walks up as a plain one does.
  String? _calendarOf(String path) {
    var folder = path.substring(0, path.lastIndexOf('/').clamp(0, path.length));
    while (folder.isNotEmpty) {
      final page = '$folder.md';
      if (properties[page]?['calendar'] == true) return page;
      final up = folder.lastIndexOf('/');
      folder = up < 0 ? '' : folder.substring(0, up);
    }
    return null;
  }

  static const calendarColors = [
    'red',
    'orange',
    'amber',
    'green',
    'teal',
    'blue',
    'violet',
    'pink',
  ];
  // Sharing and level by calendar path, where a test sets them; otherwise spaces and share
  // roots are shared and every calendar is the user's own.
  final calendarAccess = <String, (bool, CalendarLevel)>{};
  // Activity by calendar path, newest first; `before` pages past the commit it names.
  final calendarActivity = <String, List<SpaceChange>>{};
  final calendarActivityReads = <(String, String?)>[];

  @override
  Future<List<CalendarInfo>> calendars() async => [
    for (final MapEntry(key: path, value: props) in properties.entries)
      if (props['calendar'] == true)
        CalendarInfo(
          path: path,
          title: _titleOf(path) ?? 'Untitled',
          color: calendarColors.contains(props['color']) ? props['color']! as String : null,
          side: sideOf(path),
          shared:
              calendarAccess[path]?.$1 ??
              (sideOf(path).startsWith('space:') || sideOf(path).startsWith('shared:')),
          level: calendarAccess[path]?.$2 ?? CalendarLevel.owner,
        ),
  ]..sort((a, b) => a.path.compareTo(b.path));

  @override
  Future<String> createCalendar({
    required String title,
    required String color,
    required String side,
    String? parent,
  }) async {
    await changeGate?.future;
    if (title.trim().isEmpty) {
      throw const BridgeError(code: 'PATH_INVALID', message: 'Name the calendar.');
    }
    if (!calendarColors.contains(color)) {
      throw const BridgeError(code: 'PATH_INVALID', message: 'Choose one of the calendar colours.');
    }
    final path = _newPagePath(title.trim(), side, parent);
    properties[path] = {'calendar': true, 'color': color};
    return path;
  }

  @override
  Future<List<SpaceChange>> calendarChanges(String path, {String? before}) async {
    calendarActivityReads.add((path, before));
    if (sideOf(path) == 'local') {
      throw const BridgeError(
        code: 'NOT_SYNCED',
        message: 'Activity shows once the calendar is on Server.',
      );
    }
    final all = calendarActivity[path] ?? const <SpaceChange>[];
    final at = before == null ? 0 : all.indexWhere((change) => change.commit == before) + 1;
    // 50 at a time, as the server pages them.
    return at <= 0 && before != null ? const [] : all.skip(at).take(50).toList();
  }

  // A new page titled `title` inside `parent`, or at the top of `side`.
  String _newPagePath(String title, String side, String? parent) {
    final path = parent == null
        ? '${_prefix(side)}$title.md'
        : '${parent.substring(0, parent.length - '.md'.length)}/$title.md';
    _side(sideOf(path))[path] = title;
    return path;
  }

  @override
  Future<CalendarRange> calendar(String from, String to, String today) async {
    calendarReads.add((from, to));
    await _reading('calendar');
    bool within(String day) => day.compareTo(from) >= 0 && day.compareTo(to) <= 0;
    return CalendarRange(
      events: [
        for (final event in _events)
          if (event.end.compareTo(from) >= 0 && event.date.compareTo(to) <= 0) event,
      ],
      tasks: [
        for (final task in tasks)
          if (within(task.date)) task,
      ],
      overdue: [
        for (final task in tasks)
          if (!task.done && task.date.compareTo(today) < 0) task,
      ],
    );
  }

  // Ticks asked for, as (path, rev, line, done); a failure message fails the next one.
  final ticks = <(String, String, int, bool)>[];
  String? failTick;

  @override
  Future<String> setTaskDone(String path, String rev, int line, bool done) async {
    final failing = failTick;
    if (failing != null) {
      failTick = null;
      throw StateError(failing);
    }
    ticks.add((path, rev, line, done));
    final at = tasks.indexWhere((task) => task.path == path && task.line == line);
    if (at >= 0) {
      final task = tasks[at];
      tasks[at] = CalendarTask(
        path: path,
        title: task.title,
        rev: '$rev+',
        line: line,
        text: task.text,
        date: task.date,
        done: done,
      );
    }
    for (final (index, item) in taskItems.indexed) {
      if (item.path != path) continue;
      taskItems[index] = taskItem(
        path,
        item.title,
        item.text,
        line: item.line,
        rev: '$rev+',
        done: item.line == line ? done : item.done,
        due: item.due,
        tags: item.tags,
        priority: item.priority,
      );
    }
    return '$rev+';
  }

  // Every task line for the Tasks view, in the index's order; reads and adds as asked.
  final taskItems = <TaskItem>[];
  final taskReads = <TaskFilter>[];
  final addedTasks = <(String, String?, String?)>[];

  @override
  Future<TaskList> listTasks(TaskFilter filter) async {
    taskReads.add(filter);
    bool keeps(TaskItem task) {
      final due = task.due;
      if (filter.status == 'open' && task.done) return false;
      if (filter.status == 'done' && !task.done) return false;
      if (filter.noDue && due != null) return false;
      if (filter.dueFrom != null && (due == null || due.compareTo(filter.dueFrom!) < 0)) {
        return false;
      }
      if (filter.dueTo != null && (due == null || due.compareTo(filter.dueTo!) > 0)) {
        return false;
      }
      if (filter.page != null && task.path != filter.page) return false;
      return filter.tag == null || task.tags.contains(filter.tag);
    }

    return TaskList(
      tasks: [
        for (final task in taskItems)
          if (keeps(task)) task,
      ],
      more: false,
    );
  }

  @override
  Future<String> addTask(String text, {String? due, String? page}) async {
    await changeGate?.future;
    addedTasks.add((text, due, page));
    final path = page ?? await openToday();
    taskItems.add(
      taskItem(path, _titleOf(path) ?? 'Untitled', text, line: 100 + addedTasks.length, due: due),
    );
    return path;
  }

  @override
  Future<String> createEvent({
    required String title,
    required String date,
    String? time,
    String? endTime,
    String? parent,
    required String side,
  }) async {
    await changeGate?.future;
    final path = _newPagePath(title, side, parent);
    properties[path] = {'date': date, 'time': ?time, 'end_time': ?endTime};
    return path;
  }

  // Saved views by page, their file's rev, the writes made, and gallery cards by page.
  final savedViews = <String, List<SavedFolderView>>{};
  final viewWarnings = <String, List<String>>{};
  final viewSaves = <(String, List<SavedFolderView>)>[];
  final previews = <String, (String?, String)>{};
  String? failViewSave;
  var _viewRev = 0;
  final _viewRevs = <String, String>{};

  // Refuse to read a page's views and properties, or to write a property, with these words
  // while set; `definePropertyHeld` holds a new or changed one back until it completes.
  String? folderViewsFailure;
  String? definePropertyFailure;
  String? renamePropertyFailure;
  Future<void>? definePropertyHeld;

  static void _refuse(String? failure) {
    if (failure != null) throw BridgeError(code: 'IO', message: failure);
  }

  @override
  Future<FolderViewSet> folderViews(String path) async {
    _refuse(folderViewsFailure);
    return FolderViewSet(
      views: [...?savedViews[path]],
      properties: [...?propertyDefs[path]],
      warnings: [...?viewWarnings[path]],
      rev: _viewRevs[path],
    );
  }

  // Each page's own properties for its sub-pages, as its views file holds them.
  final propertyDefs = <String, List<PropertyDefinition>>{};

  // The pages directly inside `page`.
  List<String> _children(String page) {
    final inside = '${_key(page)}/';
    return [
      for (final child in pages[sideOf(page)]?.keys ?? const <String>[])
        if (child.startsWith(inside) && !child.substring(inside.length).contains('/')) child,
    ];
  }

  @override
  Future<void> defineProperty(String path, PropertyDefinition property) async {
    await definePropertyHeld;
    _refuse(definePropertyFailure);
    final defs = propertyDefs.putIfAbsent(path, () => []);
    final at = defs.indexWhere((each) => each.name == property.name);
    at < 0 ? defs.add(property) : defs[at] = property;
    _viewRevs[path] = 'views-${++_viewRev}';
  }

  @override
  Future<void> renameProperty(String path, {required String from, required String to}) async {
    _refuse(renamePropertyFailure);
    final defs = propertyDefs[path]!;
    final at = defs.indexWhere((each) => each.name == from);
    defs[at] = PropertyDefinition(name: to, kind: defs[at].kind, choices: defs[at].choices);
    for (final child in _children(path)) {
      final props = properties[child];
      if (props == null || !props.containsKey(from)) continue;
      properties[child] = {
        for (final MapEntry(:key, :value) in props.entries)
          if (key != from) key: value,
        to: props[from],
      };
    }
    _viewRevs[path] = 'views-${++_viewRev}';
  }

  @override
  Future<DeletedFolderProperty> deleteProperty(String path, String name) async {
    final defs = propertyDefs[path]!;
    final at = defs.indexWhere((each) => each.name == name);
    final property = defs.removeAt(at);
    final values = <PropertyValueAt>[];
    for (final child in _children(path)) {
      final value = properties[child]?.remove(name);
      // JSON is YAML, so the fake keeps a value as JSON text.
      if (value != null) values.add(PropertyValueAt(path: child, valueYaml: jsonEncode(value)));
    }
    _viewRevs[path] = 'views-${++_viewRev}';
    return DeletedFolderProperty(
      property: property,
      at: at,
      views: [...?savedViews[path]],
      values: values,
    );
  }

  @override
  Future<void> restoreProperty(String path, DeletedFolderProperty deleted) async {
    propertyDefs.putIfAbsent(path, () => []).insert(deleted.at, deleted.property);
    for (final value in deleted.values) {
      properties.putIfAbsent(value.path, () => {})[deleted.property.name] = jsonDecode(
        value.valueYaml,
      );
    }
    _viewRevs[path] = 'views-${++_viewRev}';
  }

  // A stand-in for vault-core's rules: blank, one line, and no other property's name.
  @override
  String? propertyNameProblem(String name, List<String> others) {
    final trimmed = name.trim().toLowerCase();
    if (trimmed.isEmpty) return 'Give the property a name.';
    if (trimmed.contains('\n')) return 'A property’s name fits on one line.';
    if (const {'status', 'date', 'title', 'tags'}.contains(trimmed)) {
      return 'CortexMD already has a property by that name. Pick another name.';
    }
    if (others.any((other) => other.trim().toLowerCase() == trimmed)) {
      return 'Another property already has that name.';
    }
    return null;
  }

  @override
  Future<String?> saveFolderViews(String path, List<SavedFolderView> views, {String? rev}) async {
    final failing = failViewSave;
    if (failing != null) {
      failViewSave = null;
      throw BridgeError(code: 'CONFLICT', message: failing);
    }
    if (rev != _viewRevs[path]) {
      throw const BridgeError(code: 'STALE_REV', message: 'The views changed elsewhere.');
    }
    viewSaves.add((path, views));
    viewWarnings.remove(path);
    if (views.isEmpty) {
      savedViews.remove(path);
      _viewRevs.remove(path);
      return null;
    }
    savedViews[path] = views;
    return _viewRevs[path] = 'views-${++_viewRev}';
  }

  // The sub-pages of `path` as vault-core filters and sorts them, simply: every condition, the
  // search over title and values, status in workflow order and empties last.
  @override
  Future<ViewRows> viewRows(
    String path, {
    required List<FolderViewFilter> filters,
    required List<FolderViewSort> sorts,
    String search = '',
    bool previews = false,
  }) async {
    await _reading('viewRows');
    final inside = '${_key(path)}/';
    final side = pages[sideOf(path)] ?? const {};
    final children = [
      for (final MapEntry(key: page, value: title) in side.entries)
        if (page.startsWith(inside) && !page.substring(inside.length).contains('/'))
          (page, title, properties[page] ?? const <String, Object?>{}),
    ];
    String text(Object? value) => switch (value) {
      null => '',
      final List<Object?> list => list.join(', '),
      _ => '$value',
    };
    String valueOf((String, String, Map<String, Object?>) child, String key) =>
        key == 'title' ? child.$2 : text(child.$3[key]);
    bool keeps((String, String, Map<String, Object?>) child, FolderViewFilter filter) {
      final value = valueOf(child, filter.property).toLowerCase();
      final wanted = (filter.value ?? '').toLowerCase();
      return switch (filter.condition) {
        'is' => value == wanted,
        'is not' => value != wanted,
        'contains' => value.contains(wanted),
        'is empty' => value.isEmpty,
        'is not empty' => value.isNotEmpty,
        'before' => value.isNotEmpty && value.compareTo(wanted) < 0,
        'after' => value.isNotEmpty && value.compareTo(wanted) > 0,
        'checked' => child.$3[filter.property] == true,
        'unchecked' => child.$3[filter.property] != true,
        _ => true,
      };
    }

    final needle = search.trim().toLowerCase();
    final kept = [
      for (final child in children)
        if (filters.every((filter) => keeps(child, filter)) &&
            (needle.isEmpty ||
                child.$2.toLowerCase().contains(needle) ||
                child.$3.values.any((value) => text(value).toLowerCase().contains(needle))))
          child,
    ];
    const order = ['active', 'review', 'backlog', 'done', 'archived'];
    // A select sorts in its choices' order, as vault-core does.
    List<String>? choicesOf(String key) => propertyDefs[path]
        ?.where((each) => each.name == key && each.kind == 'select')
        .firstOrNull
        ?.choices;
    int compare(
      (String, String, Map<String, Object?>) a,
      (String, String, Map<String, Object?>) b,
    ) {
      for (final sort in sorts) {
        final (x, y) = (valueOf(a, sort.property), valueOf(b, sort.property));
        if (x.isEmpty != y.isEmpty) return x.isEmpty ? 1 : -1;
        final (vx, vy) = (a.$3[sort.property], b.$3[sort.property]);
        final choices = choicesOf(sort.property);
        final byValue = choices != null
            ? choices.indexOf(x).compareTo(choices.indexOf(y))
            : sort.property == 'status'
            ? order.indexOf(x).compareTo(order.indexOf(y))
            : vx is num && vy is num
            ? vx.compareTo(vy)
            : x.toLowerCase().compareTo(y.toLowerCase());
        if (byValue != 0) return sort.descending ? -byValue : byValue;
      }
      return a.$2.toLowerCase().compareTo(b.$2.toLowerCase());
    }

    kept.sort(compare);
    final link = RegExp(r'^\[\[([^\]|]+)(?:\|[^\]]*)?\]\]$');
    List<RelatedPage>? related(Object? value) {
      final links = value is List ? value : [value];
      if (links.isEmpty || links.any((each) => each is! String || !link.hasMatch(each))) {
        return null;
      }
      return [
        for (final each in links.cast<String>())
          () {
            final target = '${link.firstMatch(each)!.group(1)!}.md';
            final found = side.keys.where((page) => plainPath(page) == target).firstOrNull;
            return RelatedPage(
              path: found,
              title: found == null ? target.replaceFirst(RegExp(r'\.md$'), '') : side[found]!,
            );
          }(),
      ];
    }

    return ViewRows(
      rows: [
        for (final (page, title, props) in kept)
          ViewRow(
            path: page,
            title: title,
            icon: props['icon'] as String?,
            rev: 'rev-0',
            propertiesJson: jsonEncode(props),
            relations: [
              for (final MapEntry(:key, :value) in props.entries)
                if (related(value) case final pages?) PageRelation(property: key, pages: pages),
            ],
            image: previews ? this.previews[page]?.$1 : null,
            excerpt: previews ? this.previews[page]?.$2 : null,
          ),
      ],
      total: children.length,
      more: false,
    );
  }

  @override
  Future<String> editProperties(String path, List<PropertyEdit> edits) async {
    final failing = failEdit;
    if (failing != null) {
      failEdit = null;
      throw BridgeError(code: 'CONFLICT', message: failing);
    }
    propertyEdits.add((path, edits));
    final props = properties.putIfAbsent(path, () => {});
    for (final edit in edits) {
      final value = edit.valueJson;
      value == null ? props.remove(edit.key) : props[edit.key] = jsonDecode(value);
    }
    return 'rev-${propertyEdits.length}';
  }

  // Shares and links by page path.
  final shares = <String, List<DirectAccess>>{};
  final links = <String, List<PublicLink>>{};
  var linksAvailable = true;
  final pickable = [
    const PickPerson(name: 'Grace Hopper', email: 'grace@example.com', user: 'grace', peer: true),
    const PickPerson(name: 'Alan Turing', email: 'alan@example.com', user: 'alan', peer: false),
  ];
  var _nextLink = 1;

  @override
  Future<PageAccess> pageAccess(String path) async =>
      PageAccess(pageId: 'page-1', direct: [...?shares[path]], inherited: const []);

  @override
  Future<SharedWithPerson> sharePage(
    String path, {
    String? user,
    String? email,
    String? name,
    required String level,
  }) async {
    final known = pickable.where((each) => each.user == user || each.email == email).firstOrNull;
    final access = DirectAccess(
      user: user ?? known?.user ?? 'guest-${email.hashCode}',
      name: known?.name ?? name ?? email ?? '',
      email: email ?? known?.email ?? '',
      level: level,
      guest: known == null,
    );
    shares.putIfAbsent(path, () => [])
      ..removeWhere((each) => each.user == access.user)
      ..add(access);
    return SharedWithPerson(
      access: access,
      invite: known == null
          ? const SentInvite(link: 'cortexmd://join?code=GUEST-1', emailed: false)
          : null,
    );
  }

  @override
  Future<void> unsharePage(String path, String user) async =>
      shares[path]?.removeWhere((each) => each.user == user);

  AccessImpact impact = const AccessImpact(losing: [], gaining: [], links: 0);

  @override
  Future<AccessImpact> shareImpact(String path, String to) async => impact;

  // Failures the next people lookups throw, one each, in order.
  final pickFailures = <BridgeError>[];

  @override
  Future<List<PickPerson>> peopleToPick() async {
    if (pickFailures.isNotEmpty) throw pickFailures.removeAt(0);
    return pickable;
  }

  @override
  Future<PageLinkList> pageLinks(String path) async =>
      PageLinkList(available: linksAvailable, links: [...?links[path]]);

  PublicLink _link(
    String id,
    String level,
    String scope, {
    bool password = false,
    int? expires,
    bool preview = false,
  }) => PublicLink(
    id: id,
    level: level,
    slug: 'team-notes',
    scope: scope,
    showPreview: preview,
    password: password,
    expiresAt: expires,
    createdAt: 1765180800,
    active: true,
    copyable: true,
  );

  @override
  Future<IssuedLink> createLink(String path, NewLink link) async {
    final made = _link(
      'link-${_nextLink++}',
      link.level,
      link.scope,
      password: link.password != null,
      expires: link.expiresAt,
    );
    links.putIfAbsent(path, () => []).add(made);
    return IssuedLink(link: made, url: 'https://cortex.example.com/s/team-notes-${made.id}');
  }

  @override
  Future<String> copyLink(String id) async => 'https://cortex.example.com/s/team-notes-$id';

  @override
  Future<PublicLink> updateLink(String path, String id, LinkChange change) async {
    final list = links[path]!;
    final at = list.indexWhere((each) => each.id == id);
    final old = list[at];
    final now = _link(
      id,
      change.level ?? old.level,
      change.scope ?? old.scope,
      password: change.setPassword ? change.password != null : old.password,
      expires: change.setExpiry ? change.expiresAt : old.expiresAt,
      preview: change.showPreview ?? old.showPreview,
    );
    list[at] = now;
    return now;
  }

  @override
  Future<IssuedLink> newLinkCode(String path, String id) async {
    final link = links[path]!.firstWhere((each) => each.id == id);
    return IssuedLink(link: link, url: 'https://cortex.example.com/s/team-notes-new-$id');
  }

  @override
  Future<void> revokeLink(String path, String id) async =>
      links[path]?.removeWhere((each) => each.id == id);

  var marks = <SharedMark>[];

  @override
  List<SharedMark> sharedMarks() => marks;

  final spaceList = <SpaceInfo>[];
  final members = <String, List<SpaceMember>>{};
  final changes = <String, List<SpaceChange>>{};

  // Each space with the links the fake GitHub holds for it, as app-core's cached list has.
  @override
  List<SpaceInfo> spaces() => [
    for (final space in spaceList)
      _spaceWith(space, repos: github.spaceRepos['space:${space.slug}'] ?? space.repos),
  ];

  SpaceInfo _space(String name) => SpaceInfo(
    slug: name.toLowerCase().replaceAll(' ', '-'),
    name: name,
    role: 'owner',
    agents: 'read_write',
    archived: false,
    members: 1,
    repos: const [],
  );

  @override
  Future<SpaceInfo> createSpace(String name) async {
    await changeGate?.future;
    final space = _space(name);
    spaceList.add(space);
    return space;
  }

  // Failures the next member lists throw, one each, in order.
  final memberFailures = <BridgeError>[];

  @override
  Future<List<SpaceMember>> spaceMembers(String slug) async {
    await _reading('members');
    if (memberFailures.isNotEmpty) throw memberFailures.removeAt(0);
    return [...?members[slug]];
  }

  @override
  Future<AddedMember> addSpaceMember(
    String slug, {
    String? user,
    String? email,
    String? name,
    required String role,
  }) async {
    final member = SpaceMember(
      user: user ?? 'guest',
      name: name ?? email ?? user ?? '',
      email: email ?? '',
      role: role,
      guest: user == null,
    );
    members.putIfAbsent(slug, () => []).add(member);
    return AddedMember(member: member);
  }

  @override
  Future<void> setSpaceRole(String slug, String user, String role) async {
    final list = members[slug]!;
    final at = list.indexWhere((each) => each.user == user);
    final old = list[at];
    list[at] = SpaceMember(
      user: user,
      name: old.name,
      email: old.email,
      role: role,
      guest: old.guest,
    );
  }

  @override
  Future<void> removeSpaceMember(String slug, String user) async =>
      members[slug]?.removeWhere((each) => each.user == user);

  // Holds Make into a space… until completed, to see its progress.
  Completer<void>? makeSpaceGate;

  @override
  Future<SpaceInfo> makeSpace(String path, String name) async {
    await makeSpaceGate?.future;
    final space = _space(name);
    spaceList.add(space);
    return space;
  }

  @override
  Future<String> spaceToPersonal(String slug) async => 'server:Team notes.md';

  // A space's changes are the first page; an older page is empty, after `olderChangesGate`.
  Completer<void>? olderChangesGate;

  @override
  Future<List<SpaceChange>> spaceChanges(String slug, {String? before}) async {
    if (before == null) return [...?changes[slug]];
    await olderChangesGate?.future;
    return const [];
  }

  // A diff waits for `changeDiffGate`; a failure fails the next read.
  Completer<void>? changeDiffGate;
  final changeDiffFailures = <BridgeError>[];

  @override
  Future<ChangeDiff> spaceChangeDiff(String path, String commit) async {
    await changeDiffGate?.future;
    if (changeDiffFailures.isNotEmpty) throw changeDiffFailures.removeAt(0);
    return changeDiff;
  }

  var changeDiff = const ChangeDiff(
    made: false,
    deleted: false,
    hunks: [
      [
        DiffLine(kind: 'same', text: 'Plans for the week'),
        DiffLine(kind: 'removed', text: 'Ship the calendar'),
        DiffLine(kind: 'added', text: 'Ship the calendar and the share dialog'),
      ],
    ],
  );

  // A space owner's changes, as (what, slug, value); a failure fails the next one.
  final spaceEdits = <(String, String, String)>[];
  final spaceEditFailures = <BridgeError>[];

  void _spaceEdit(String what, String slug, String value, SpaceInfo Function(SpaceInfo) after) {
    if (spaceEditFailures.isNotEmpty) throw spaceEditFailures.removeAt(0);
    spaceEdits.add((what, slug, value));
    final at = spaceList.indexWhere((each) => each.slug == slug);
    if (at >= 0) spaceList[at] = after(spaceList[at]);
  }

  SpaceInfo _spaceWith(
    SpaceInfo space, {
    String? name,
    String? agents,
    String? role,
    List<String>? repos,
  }) => SpaceInfo(
    slug: space.slug,
    name: name ?? space.name,
    role: role ?? space.role,
    agents: agents ?? space.agents,
    archived: space.archived,
    members: space.members,
    repos: repos ?? space.repos,
  );

  @override
  Future<void> renameSpace(String slug, String name) async =>
      _spaceEdit('rename', slug, name, (space) => _spaceWith(space, name: name));

  @override
  Future<void> setSpaceAgents(String slug, String agents) async =>
      _spaceEdit('agents', slug, agents, (space) => _spaceWith(space, agents: agents));

  @override
  Future<void> transferSpace(String slug, String user) async {
    await changeGate?.future;
    _spaceEdit('transfer', slug, user, (space) => _spaceWith(space, role: 'editor'));
  }

  @override
  Future<void> deleteSpace(String slug) async {
    _spaceEdit('delete', slug, '', (space) => space);
    spaceList.removeWhere((each) => each.slug == slug);
  }

  // The vault folders opened here, and what checking a picked folder answers.
  var vaults = <KnownVault>[
    const KnownVault(root: '/vault', name: 'vault', open: true),
    const KnownVault(root: '/home/me/Work notes', name: 'Work notes', open: false),
  ];
  var folderChoice = const FolderChoice(
    status: 'confirm',
    name: 'Recipes',
    message: '',
    network: false,
    folder: 'notes',
    notes: 12,
    more: false,
  );
  // Vaults opened (a root, or `chosen`), checked and forgotten; a failure fails the next open.
  final vaultsOpened = <String>[];
  final foldersChecked = <String>[];
  final vaultFailures = <BridgeError>[];

  @override
  Future<List<KnownVault>> listVaults() async => [...vaults];

  @override
  Future<FolderChoice> checkVaultFolder(String folder) async {
    foldersChecked.add(folder);
    return folderChoice;
  }

  @override
  Future<void> openChosenVault() async {
    if (vaultFailures.isNotEmpty) throw vaultFailures.removeAt(0);
    vaultsOpened.add('chosen');
  }

  @override
  Future<void> openKnownVault(String root) async {
    await changeGate?.future;
    if (vaultFailures.isNotEmpty) throw vaultFailures.removeAt(0);
    vaultsOpened.add(root);
  }

  // Holds Try again open until completed, when set.
  Completer<void>? reopening;

  // Opens the saved folder as `reopened`, clearing the fallback as app-core does.
  @override
  Future<void> reopenVault() async {
    await reopening?.future;
    if (vaultFailures.isNotEmpty) throw vaultFailures.removeAt(0);
    vaultsOpened.add('reopened');
    fallback = null;
  }

  @override
  Future<void> forgetVault(String root) async => vaults = [
    for (final each in vaults)
      if (each.root != root) each,
  ];

  // Pages shown in the file manager; nothing opens on the desktop. A failure fails the next.
  final revealed = <String>[];
  final revealFailures = <BridgeError>[];

  @override
  Future<void> revealPage(String path) async {
    if (revealFailures.isNotEmpty) throw revealFailures.removeAt(0);
    revealed.add(path);
  }

  // GitHub pages opened in the browser; nothing opens on the desktop.
  final openedLinks = <String>[];

  @override
  Future<void> openGitHubLink(String url) async => openedLinks.add(url);

  var agents = const AgentAccess(enabled: true, port: 7457, status: 'running', tokenSaved: true);
  var endpointTokens = 0;

  @override
  Future<AgentAccess> agentAccess() async => agents;

  @override
  Future<AgentAccess> setAgentAccess(bool enabled) async => agents = AgentAccess(
    enabled: enabled,
    port: agents.port,
    status: enabled ? 'running' : 'off',
    tokenSaved: agents.tokenSaved,
  );

  @override
  Future<AgentAccess> setAgentPort(int port) async => agents = AgentAccess(
    enabled: agents.enabled,
    port: port,
    status: agents.status,
    tokenSaved: agents.tokenSaved,
  );

  @override
  Future<AgentAccess> newAgentToken() async {
    endpointTokens++;
    return agents;
  }

  @override
  Future<String> agentMcpConfig() async => '{"mcpServers":{"cortexmd":{}}}';

  // How connecting Claude Code goes: why it fails, whether an old token stays, and a hold on it.
  BridgeError? claudeFails;
  var claudeTokenKept = false;
  Completer<void>? claudeGate;

  @override
  Future<ClaudeConnected> connectClaudeCode(String deviceName) async {
    await claudeGate?.future;
    if (claudeFails case final failure?) throw failure;
    await createAgentToken('Claude Code on $deviceName');
    return ClaudeConnected(oldTokenKept: claudeTokenKept);
  }

  // What this device said it edits, in order; others editing by space slug.
  final editingSaid = <String?>[];
  final presence = <String, List<PageEditing>>{};

  @override
  void setEditing(String? path) => editingSaid.add(path);

  @override
  List<PageEditing> spacePresence(String slug) => [...?presence[slug]];

  @override
  String get appVersion => '0.0.0-test';

  @override
  Stream<AppEvent> get events => eventSink.stream;

  @override
  void foreground() => foregrounds++;

  // Times the app asked to catch up with the server.
  var foregrounds = 0;

  // Rights by page path (Edit, no new threads otherwise); review blocks by page path, and
  // the threads each block holds, keyed by the block's text.
  final rights = <String, PageRights>{};
  final reviews = <String, String>{};
  final threads = <String, List<ReviewThread>>{};
  // Thread operations, as `op path args…`, in order; `answerThreads` makes each one's page.
  final threadOps = <String>[];
  PageDoc Function(String path)? answerThreads;
  // Fails the next thread operation or import with this message.
  String? failNext;
  // Imports, as (path, rev, at, name, size); `fileGate` holds them, thread operations and
  // block moves until completed.
  final imports = <(String, String, int?, String?, int)>[];
  Completer<void>? fileGate;
  Uint8List? clipboardPng;
  final pdfReads = <String>[];
  // Fails this many PDF page draws before drawing again.
  int pdfFails = 0;

  void _maybeFail() {
    final failing = failNext;
    if (failing == null) return;
    failNext = null;
    throw BridgeError(code: 'CONFLICT', message: failing);
  }

  Future<PageDoc> _threadOp(String op) async {
    await fileGate?.future;
    _maybeFail();
    threadOps.add(op);
    final path = op.split(' ')[1];
    return answerThreads?.call(path) ?? await readPage(path);
  }

  @override
  PageRights pageRights(String path) =>
      rights[path] ?? const PageRights(access: EditAccess.edit, startsThreads: false);

  @override
  List<ReviewThread> reviewThreads(String review) => threads[review] ?? const [];

  @override
  Future<ThreadAnswer> startThread(String path, String anchor, String text) async =>
      ThreadAnswer(queued: threadsQueue, page: await _threadOp('start $path $anchor: $text'));

  // E3 (event popover): new threads queue as though the server were offline.
  var threadsQueue = false;

  @override
  Future<PageDoc> replyThread(String path, String rev, String id, String text) =>
      _threadOp('reply $path $id: $text');

  @override
  Future<PageDoc> resolveThread(String path, String rev, String id) =>
      _threadOp('resolve $path $id');

  @override
  Future<PageDoc> acceptChange(String path, String rev, String id) => _threadOp('accept $path $id');

  @override
  Future<ThreadAnswer> deleteThreadComment(String path, String id, String comment) async =>
      ThreadAnswer(queued: false, page: await _threadOp('delete $path $id $comment'));

  @override
  Future<String?> signedInUser() async => _server.user;

  @override
  Future<PdfPage> pdfFirstPage(String file, int width) async {
    pdfReads.add(file);
    if (pdfFails > 0) {
      pdfFails--;
      throw const BridgeError(code: 'INTERNAL', message: 'The PDF can’t be read.');
    }
    return PdfPage(png: Uint8List(0), width: width, height: width * 4 ~/ 3);
  }

  @override
  Future<ImportedEmbed> importFile(
    String path,
    String rev, {
    int? at,
    String? name,
    required Uint8List bytes,
  }) async {
    await fileGate?.future;
    _maybeFail();
    imports.add((path, rev, at, name, bytes.length));
    final src = 'file-${imports.length}.png';
    return ImportedEmbed(src: src, name: name, page: await readPage(path));
  }

  @override
  Future<Uint8List?> clipboardImage() async => clipboardPng;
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

class _FakeImageSource implements WebImageSource {
  _FakeImageSource(this._backend) {
    _backend.webSources++;
  }

  final FakeBackend _backend;

  @override
  Future<WebPicture> load(Uri address) async {
    _backend.webRequests.add('$address');
    final answer = _backend.webPictures['$address'] ?? WebImageProblem.failed;
    if (answer is WebImageProblem) throw answer;
    return answer is Completer<WebPicture> ? answer.future : answer as WebPicture;
  }

  @override
  void close() {}
}
