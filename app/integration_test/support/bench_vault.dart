// The interaction bench's vault, page for page as bench/vaultTree.js makes it: 1% of
// pages at the top level, the rest nested under an earlier page, up to 5 deep.
import 'dart:io';

const _topLevelPerMille = 10;
const _maxDepth = 5;
const _iconPercent = 5;
const _words = [
  'sync',
  'merge',
  'meeting',
  'roadmap',
  'editor',
  'sidebar',
  'release',
  'journal',
  'budget',
  'review',
  'server',
  'layout',
  'palette',
  'plan',
  'notes',
  'draft',
];
// As e2e/interactions.mjs writes under each page.
final _body = [
  for (var index = 0; index < 30; index++) 'Paragraph $index with some words to select and format.',
].join('\n\n');

const _mask = 0xFFFFFFFF;

int _imul(int a, int b) => (a * b) & _mask;

// Mulberry32, as in vaultTree.js.
double Function() _random(int seed) {
  var state = seed & _mask;
  return () {
    state = (state + 0x6d2b79f5) & _mask;
    var value = state;
    value = _imul(value ^ (value >>> 15), value | 1);
    value ^= (value + _imul(value ^ (value >>> 7), value | 61)) & _mask;
    return ((value ^ (value >>> 14)) & _mask) / 4294967296;
  };
}

typedef BenchPage = ({String path, String title, bool icon});

List<BenchPage> vaultPages(int count, {int seed = 0x5eedc0de}) {
  final next = _random(seed);
  T pick<T>(List<T> list) => list[(next() * list.length).floor()];
  final topLevel = (count * _topLevelPerMille ~/ 1000).clamp(1, count);
  final parents = <({String key, int depth})>[];
  final pages = <BenchPage>[];
  for (var index = 0; index < count; index++) {
    final title = '${pick(_words)} ${pick(_words)} $index';
    final name = title.replaceAll(' ', '-');
    var key = name;
    var depth = 1;
    if (index >= topLevel) {
      var parent = pick(parents);
      while (parent.depth >= _maxDepth) {
        parent = pick(parents);
      }
      key = '${parent.key}/$name';
      depth = parent.depth + 1;
    }
    parents.add((key: key, depth: depth));
    pages.add((path: '$key.md', title: title, icon: next() * 100 < _iconPercent));
  }
  return pages;
}

const _statuses = ['active', 'review', 'backlog', 'done', 'archived'];

// The calendar's, folder views' and Tasks view's pages, beside the generated ones: `events`
// pages dated two a day around `today`, a Board page with `rows` sub-pages holding a status,
// tags and a priority, a Shelf page with `shelf` sub-pages each related to a Board item, and
// `tasks` to-do lines over pages of ten, due around `today` or not.
void writeViewPages(
  Directory vault,
  String today, {
  int events = 300,
  int rows = 200,
  int shelf = 500,
  int tasks = 1000,
}) {
  final day = DateTime.parse(today);
  String dated(int offset) => day.add(Duration(days: offset)).toIso8601String().substring(0, 10);
  void page(String path, String frontmatter) {
    final file = File('${vault.path}/$path')..parent.createSync(recursive: true);
    file.writeAsStringSync('---\n$frontmatter---\n\n$_body\n');
  }

  page('Events.md', 'title: Events\n');
  for (var index = 0; index < events; index++) {
    final time = index.isEven ? 'time: "09:30"\n' : '';
    page(
      'Events/Event $index.md',
      'title: Event $index\ndate: ${dated(index ~/ 2 - events ~/ 4)}\n$time',
    );
  }
  page('Board.md', 'title: Board\n');
  for (var index = 0; index < rows; index++) {
    page(
      'Board/Item $index.md',
      'title: Item $index\nstatus: ${_statuses[index % _statuses.length]}\n'
          'tags: [${_words[index % _words.length]}]\npriority: ${index * 7 % 31}\n',
    );
  }
  page('Shelf.md', 'title: Shelf\n');
  for (var index = 0; index < shelf; index++) {
    page(
      'Shelf/Book $index.md',
      'title: Book $index\nstatus: ${_statuses[index % _statuses.length]}\n'
          'date: ${dated(index % 60 - 30)}\nowner: "[[Board/Item ${index % rows}]]"\n',
    );
  }
  for (var first = 0; first < tasks; first += 10) {
    final lines = [
      for (var index = first; index < first + 10 && index < tasks; index++)
        '- [${index % 4 == 0 ? 'x' : ' '}] Task $index #${_words[index % _words.length]}'
            '${index % 3 == 0 ? '' : ' 📅 ${dated(index % 40 - 10)}'}',
    ];
    File('${vault.path}/Tasks/List ${first ~/ 10}.md')
      ..parent.createSync(recursive: true)
      ..writeAsStringSync('---\ntitle: List ${first ~/ 10}\n---\n\n${lines.join('\n')}\n');
  }
}

void writeVault(Directory vault, List<BenchPage> pages) {
  for (final page in pages) {
    final file = File('${vault.path}/${page.path}');
    file.parent.createSync(recursive: true);
    final icon = page.icon ? 'icon: 📄\n' : '';
    file.writeAsStringSync('---\ntitle: ${page.title}\n$icon---\n\n$_body\n');
  }
}
