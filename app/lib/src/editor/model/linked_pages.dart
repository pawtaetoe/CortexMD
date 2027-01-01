// The pages a page's lines link to, for showing its sub-pages once each: where a line links
// one, or after the text when none does.
import 'document.dart';
import 'inline.dart';
import 'line.dart';

// Lines don't change, so each one's links are read once.
final _linksCache = Expando<Set<String>>();

// A link's target as compared: no heading, `.md` or capitals.
String linkKey(String target) =>
    target.split('#').first.trim().replaceFirst(RegExp(r'\.md$'), '').toLowerCase();

// Every page `doc` links to, as `linkKey`s, its tables' links too.
Set<String> linkedPages(EditorDocument doc) => {for (final line in doc.lines) ..._linksIn(line)};

Set<String> _linksIn(Line line) => _linksCache[line] ??= {
  if (line.isText)
    for (final run in line.inline.runs) ..._targets(run.atom)
  else
    ..._targets(line.node),
};

Iterable<String> _targets(Object? node) sync* {
  if (node is List) {
    yield* node.expand(_targets);
  } else if (node is Map) {
    final attrs = node['attrs'];
    if (node['type'] == 'wikilink' && attrs is Map) {
      yield linkKey(attrs['target'] as String? ?? '');
    }
    yield* _targets(node['content']);
  }
}

// Whether `line` is a paragraph outside any list with one inline block and no words.
bool holdsOnlyAtom(Line line) =>
    line.kind == LineKind.paragraph && line.itemDepth < 0 && line.text == atomChar;
