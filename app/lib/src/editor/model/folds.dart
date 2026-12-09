// Collapsible H1–H3 sections (docs/03 §3), as the React editor's headingFolds: a view
// state only, so the document and its Markdown never change. Folds are kept on the device
// by each heading's key, `level:index:text`.
import 'document.dart';
import 'inline.dart';
import 'line.dart';

const _maxLevel = 3;

// Whether line `index` is an H1–H3 that is a block of its own (not in a list item).
bool canFold(EditorDocument doc, int index) {
  final line = doc[index];
  return line.kind == LineKind.heading && line.level <= _maxLevel && line.itemDepth < 0;
}

// The end (exclusive) of what heading `index` folds away: the lines after it up to the next
// heading of the same or a higher level beside it, or the end of its quote or callout.
int sectionEnd(EditorDocument doc, int index) {
  final heading = doc[index];
  final container = heading.path;
  var at = index + 1;
  for (; at < doc.length; at++) {
    final line = doc[at];
    if (!_within(line.path, container)) break;
    if (line.path.length == container.length &&
        line.kind == LineKind.heading &&
        line.level <= heading.level) {
      break;
    }
  }
  return at;
}

bool _within(List<Frame> path, List<Frame> container) {
  if (path.length < container.length) return false;
  for (var at = 0; at < container.length; at++) {
    if (!identical(path[at], container[at])) return false;
  }
  return true;
}

// Each foldable heading's line id and key. The key counts earlier headings of the same
// level and text, so it survives edits elsewhere in the page.
Map<int, String> headingKeys(EditorDocument doc) {
  final seen = <String, int>{};
  final keys = <int, String>{};
  for (var at = 0; at < doc.length; at++) {
    if (!canFold(doc, at)) continue;
    final line = doc[at];
    final text = line.text.replaceAll(atomChar, '');
    final named = '${line.level}:$text';
    final index = seen[named] ?? 0;
    seen[named] = index + 1;
    keys[line.id] = '${line.level}:$index:$text';
  }
  return keys;
}

// The lines of the headings `keys` name.
Set<int> foldedLines(EditorDocument doc, List<String> keys) {
  if (keys.isEmpty) return {};
  final wanted = keys.toSet();
  return {
    for (final MapEntry(:key, :value) in headingKeys(doc).entries)
      if (wanted.contains(value)) key,
  };
}
