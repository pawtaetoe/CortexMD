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

void writeVault(Directory vault, List<BenchPage> pages) {
  for (final page in pages) {
    final file = File('${vault.path}/${page.path}');
    file.parent.createSync(recursive: true);
    final icon = page.icon ? 'icon: 📄\n' : '';
    file.writeAsStringSync('---\ntitle: ${page.title}\n$icon---\n\n$_body\n');
  }
}
