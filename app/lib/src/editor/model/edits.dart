// The editor's changes to the document, each recorded as line splices on an `Edit`, so
// one undo step takes back the whole change. Each returns where the caret goes, or null
// when it does not apply and changed nothing.
import 'document.dart';
import 'history.dart';
import 'inline.dart';
import 'line.dart';
import 'selection.dart';

class Edit {
  Edit(this.doc);

  final EditorDocument doc;
  final steps = <Step>[];

  bool get isEmpty => steps.isEmpty;

  void splice(int index, int count, List<Line> inserted) {
    final removed = doc.lines.sublist(index, index + count);
    doc.splice(index, count, inserted);
    steps.add(Step(index, removed, inserted));
  }

  void set(int index, Line line) => splice(index, 1, [line]);
}

// Whether line `index` is the first in its container at `depth`.
bool startsFrame(EditorDocument doc, int index, int depth) {
  if (index == 0) return true;
  final before = doc[index - 1].path;
  return before.length <= depth || !identical(before[depth], doc[index].path[depth]);
}

// The end (exclusive) of the run of lines from `index` sharing its container at `depth`.
int frameEnd(EditorDocument doc, int index, int depth) {
  final frame = doc[index].path[depth];
  var end = index + 1;
  while (end < doc.length &&
      doc[end].path.length > depth &&
      identical(doc[end].path[depth], frame)) {
    end++;
  }
  return end;
}

// Start (inclusive) of the run of lines up to `index` sharing its container at `depth`.
int frameStart(EditorDocument doc, int index, int depth) {
  final frame = doc[index].path[depth];
  var start = index;
  while (start > 0 &&
      doc[start - 1].path.length > depth &&
      identical(doc[start - 1].path[depth], frame)) {
    start--;
  }
  return start;
}

// `text` with `marks` in place of [start, end) of line `index`.
DocPosition replaceText(Edit edit, int index, int start, int end, String text, List<Mark> marks) {
  final line = edit.doc[index];
  edit.set(index, line.copyWith(inline: line.inline.replace(start, end, text, marks)));
  return DocPosition(line.id, start + text.length);
}

// Deletes the selected text; across lines, the first line takes the rest of the last.
DocPosition deleteRange(Edit edit, OrderedRange range) {
  final doc = edit.doc;
  final first = doc[range.startLine];
  if (range.startLine == range.endLine) {
    edit.set(
      range.startLine,
      first.copyWith(inline: first.inline.splice(range.startOffset, range.endOffset, Inline.empty)),
    );
    return DocPosition(first.id, range.startOffset);
  }
  final last = doc[range.endLine];
  // What is left of a source block stays one.
  if (last.isSource && !first.isSource && range.endOffset < last.length) {
    edit.splice(range.startLine, range.endLine - range.startLine + 1, [
      first.copyWith(inline: first.inline.slice(0, range.startOffset)),
      last.copyWith(inline: last.inline.slice(range.endOffset)),
    ]);
    return DocPosition(first.id, range.startOffset);
  }
  final rest = last.isText ? last.inline.slice(range.endOffset) : Inline.empty;
  final merged = first.copyWith(inline: first.inline.slice(0, range.startOffset) + rest);
  edit.splice(range.startLine, range.endLine - range.startLine + 1, [merged]);
  return DocPosition(first.id, range.startOffset);
}

// Enter at `offset` in text line `index`: a list item's first line splits the item (its
// nested lines follow the new one); any other line splits in place.
DocPosition splitLine(Edit edit, int index, int offset) {
  final doc = edit.doc;
  final line = doc[index];
  final before = line.inline.slice(0, offset);
  final after = line.inline.slice(offset);
  // A toggle's summary splits into the start of its body.
  if (line.isSummary) {
    final next = index + 1 < doc.length ? doc[index + 1].path : const <Frame>[];
    final inside =
        next.length > line.path.length && identical(next[line.path.length - 1], line.path.last);
    final body = inside ? next[line.path.length] : Frame('detailsContent');
    final moved = doc.newLine(LineKind.paragraph, [...line.path, body], inline: after);
    edit.splice(index, 1, [line.copyWith(inline: before), moved]);
    return DocPosition(moved.id, 0);
  }
  final depth = line.itemDepth;
  if (depth >= 0 && startsFrame(doc, index, depth)) {
    final item = line.path[depth].sibling();
    List<Frame> moved(Line of) => [
      ...of.path.sublist(0, depth),
      item,
      ...of.path.sublist(depth + 1),
    ];
    final end = frameEnd(doc, index, depth);
    final next = doc.newLine(LineKind.paragraph, moved(line), inline: after);
    edit.splice(index, end - index, [
      line.copyWith(inline: before),
      next,
      for (var at = index + 1; at < end; at++) doc[at].withPath(moved(doc[at])),
    ]);
    return DocPosition(next.id, 0);
  }
  // A heading or source block split before its end stays one on both sides.
  final same = (line.kind == LineKind.heading || line.isSource) && offset < line.length;
  final next = doc.newLine(
    same ? line.kind : LineKind.paragraph,
    line.path,
    attrs: same ? line.attrs : null,
    inline: after,
  );
  edit.splice(index, 1, [line.copyWith(inline: before), next]);
  return DocPosition(next.id, 0);
}

// Takes the list item holding line `index` out of its list: its lines lose the list and
// item, and lists nested in it stay lists.
bool liftItem(Edit edit, int index) {
  final doc = edit.doc;
  final depth = doc[index].itemDepth;
  if (depth < 1) return false;
  final start = frameStart(doc, index, depth);
  final end = frameEnd(doc, index, depth);
  edit.splice(start, end - start, [
    for (var at = start; at < end; at++)
      doc[at].withPath([...doc[at].path.sublist(0, depth - 1), ...doc[at].path.sublist(depth + 1)]),
  ]);
  return true;
}

// Tab: the item holding line `index` moves into the item before it, at the end of its
// nested list of the same kind (made when there is none).
bool indentItem(Edit edit, int index) {
  final doc = edit.doc;
  final depth = doc[index].itemDepth;
  if (depth < 1) return false;
  final start = frameStart(doc, index, depth);
  if (start == 0) return false;
  final list = doc[index].path[depth - 1];
  final above = doc[start - 1].path;
  if (above.length <= depth || !identical(above[depth - 1], list)) return false;
  final previous = above[depth];
  final nested =
      above.length > depth + 2 && above[depth + 1].isList && above[depth + 1].type == list.type
      ? above[depth + 1]
      : Frame(list.type, list.type == 'orderedList' ? null : list.attrs);
  final end = frameEnd(doc, index, depth);
  edit.splice(start, end - start, [
    for (var at = start; at < end; at++)
      doc[at].withPath([
        ...doc[at].path.sublist(0, depth),
        previous,
        nested,
        ...doc[at].path.sublist(depth),
      ]),
  ]);
  return true;
}

// Shift+Tab: a nested item moves out to follow the item holding it, taking the items after
// it in its list as its own nested items. False for an item at the top of its list.
bool outdentItem(Edit edit, int index) {
  final doc = edit.doc;
  final depth = doc[index].itemDepth;
  if (depth < 3 || !doc[index].path[depth - 2].isItem) return false;
  final item = doc[index].path[depth];
  final start = frameStart(doc, index, depth);
  final end = frameEnd(doc, index, depth);
  final siblingsEnd = frameEnd(doc, start, depth - 1);
  List<Frame> lifted(Line line) => [
    ...line.path.sublist(0, depth - 2),
    ...line.path.sublist(depth),
  ];
  final own = [for (var at = start; at < end; at++) doc[at].withPath(lifted(doc[at]))];
  final list = doc[index].path[depth - 1];
  final last = own.last.path;
  final nested = last.length > depth && last[depth - 1].isList && last[depth - 1].type == list.type
      ? last[depth - 1]
      : Frame(list.type, list.attrs);
  edit.splice(start, siblingsEnd - start, [
    ...own,
    for (var at = end; at < siblingsEnd; at++)
      doc[at].withPath([
        ...doc[at].path.sublist(0, depth - 2),
        item,
        nested,
        ...doc[at].path.sublist(depth),
      ]),
  ]);
  return true;
}

// Backspace at the start of text line `index`:
// - A list item's first line leaves its list, or moves out a level when nested.
// - A quote's or callout's first line leaves it.
// - A heading or code block turns into a paragraph; a source block stays one.
// - Otherwise the line joins the text line before it; an empty one after a block that
//   isn't text is removed.
DocPosition? joinBackward(Edit edit, int index) {
  final doc = edit.doc;
  final line = doc[index];
  final here = DocPosition(line.id, 0);
  final depth = line.itemDepth;
  if (depth >= 0 && startsFrame(doc, index, depth)) {
    return outdentItem(edit, index) || liftItem(edit, index) ? here : null;
  }
  if (line.path.isNotEmpty &&
      line.path.last.isQuote &&
      startsFrame(doc, index, line.path.length - 1)) {
    edit.set(index, line.withPath(line.path.sublist(0, line.path.length - 1)));
    return here;
  }
  if (line.isSummary) {
    unwrapToggle(edit, index);
    return here;
  }
  if (line.isSource) return null;
  if (line.kind != LineKind.paragraph) {
    edit.set(index, line.copyWith(kind: LineKind.paragraph));
    return here;
  }
  if (index == 0) return null;
  final previous = doc[index - 1];
  if (previous.isText) {
    edit.splice(index - 1, 2, [previous.copyWith(inline: previous.inline + line.inline)]);
    return DocPosition(previous.id, previous.length);
  }
  if (line.text.isNotEmpty) return null;
  final before = doc.textLineFrom(index - 1, -1);
  final after = before < 0 ? doc.textLineFrom(index + 1, 1) : -1;
  // The page's only text line stays, as the caret has nowhere else to go.
  if (before < 0 && after < 0) return null;
  final caret = before >= 0
      ? DocPosition(doc[before].id, doc[before].length)
      : DocPosition(doc[after].id, 0);
  edit.splice(index, 1, const []);
  return caret;
}

// Delete at the end of text line `index`: the next text line joins it, unless its Markdown
// would become plain text.
DocPosition? joinForward(Edit edit, int index) {
  final doc = edit.doc;
  if (index + 1 >= doc.length || !doc[index + 1].isText) return null;
  final line = doc[index];
  if (doc[index + 1].isSource && !line.isSource) return null;
  edit.splice(index, 2, [line.copyWith(inline: line.inline + doc[index + 1].inline)]);
  return DocPosition(line.id, line.length);
}

// Adds `mark` to the selected text in place of one of its type, or takes that type off with
// `remove`: by default, when all of the text has it already.
bool markRange(Edit edit, OrderedRange range, Mark mark, {bool? remove}) {
  final doc = edit.doc;
  final parts = <(int, int, int)>[];
  for (var at = range.startLine; at <= range.endLine; at++) {
    final line = doc[at];
    if (line.kind != LineKind.paragraph && line.kind != LineKind.heading) continue;
    final from = at == range.startLine ? range.startOffset : 0;
    final to = at == range.endLine ? range.endOffset : line.length;
    if (from < to) parts.add((at, from, to));
  }
  if (parts.isEmpty) return false;
  final off =
      remove ?? parts.every((part) => doc[part.$1].inline.hasMark(part.$2, part.$3, mark.type));
  for (final (at, from, to) in parts) {
    final line = doc[at];
    edit.set(at, line.copyWith(inline: line.inline.withMark(from, to, mark, remove: off)));
  }
  return true;
}

// Puts `replaced` in place of container `frame` in the paths of all its lines; the new
// frame, or null when no line holds `frame`.
Frame? replaceFrame(Edit edit, Frame frame, Frame replaced) {
  final doc = edit.doc;
  for (var at = 0; at < doc.length; at++) {
    final depth = doc[at].path.indexWhere((one) => identical(one, frame));
    if (depth < 0) continue;
    final end = frameEnd(doc, at, depth);
    edit.splice(at, end - at, [
      for (var line = at; line < end; line++)
        doc[line].withPath([...doc[line].path]..[depth] = replaced),
    ]);
    return replaced;
  }
  return null;
}

// Ticks or unticks the task item `item`.
void setChecked(Edit edit, Frame item, bool checked) =>
    replaceFrame(edit, item, Frame(item.type, {...?item.attrs, 'checked': checked}));

// Takes the toggle whose summary is line `index` apart: the summary and its body become
// plain lines where the toggle stood.
void unwrapToggle(Edit edit, int index) {
  final doc = edit.doc;
  final depth = doc[index].path.length - 1;
  final end = frameEnd(doc, index, depth);
  edit.splice(index, end - index, [
    for (var at = index; at < end; at++)
      doc[at].withPath([
        ...doc[at].path.sublist(0, depth),
        // Body lines leave both the toggle and its body.
        ...doc[at].path.sublist(at == index ? depth + 1 : depth + 2),
      ]),
  ]);
}

final _heading = RegExp(r'^(#{1,3}) $');
final _bullet = RegExp(r'^[-*] $');
final _ordered = RegExp(r'^(\d{1,9})\. $');
final _task = RegExp(r'^\[( |x)?\] $');
final _quote = RegExp(r'^> $');
final _fence = RegExp(r'^```([A-Za-z0-9_+#.-]*) $');

// Whether line `index` is a paragraph Markdown typed at its start can turn into a block:
// not a list item's first line, which is already a block of its own kind.
bool _shortcutTakes(EditorDocument doc, int index) {
  final line = doc[index];
  final depth = line.itemDepth;
  return line.kind == LineKind.paragraph && !(depth >= 0 && startsFrame(doc, index, depth));
}

// Markdown typed at the start of a paragraph turns it into that block (`# `, `- `, `* `,
// `1. `, `[] `, `> `, ```` ```lang ````), the trigger removed; `caret` is just after it.
DocPosition? markdownShortcut(Edit edit, int index, int caret) {
  final doc = edit.doc;
  final line = doc[index];
  if (!_shortcutTakes(doc, index)) return null;
  final typed = line.text.substring(0, caret);
  final rest = line.inline.slice(caret);
  final here = DocPosition(line.id, 0);
  if (_heading.firstMatch(typed) case final match?) {
    edit.set(
      index,
      line.copyWith(kind: LineKind.heading, attrs: {'level': match[1]!.length}, inline: rest),
    );
    return here;
  }
  if (_fence.firstMatch(typed) case final match?) {
    final language = match[1]!;
    edit.set(
      index,
      line.copyWith(
        kind: LineKind.code,
        attrs: {'language': language.isEmpty ? null : language},
        inline: rest,
      ),
    );
    return here;
  }
  if (_quote.hasMatch(typed)) {
    edit.set(index, line.withPath([...line.path, Frame('blockquote')]).copyWith(inline: rest));
    return here;
  }
  final (String, Map<String, Object?>?)? list = switch (typed) {
    _ when _bullet.hasMatch(typed) => ('bulletList', null),
    _ when _task.hasMatch(typed) => ('taskList', {'checked': _task.firstMatch(typed)![1] == 'x'}),
    _ => switch (_ordered.firstMatch(typed)) {
      final match? => ('orderedList', {'start': int.parse(match[1]!)}),
      null => null,
    },
  };
  if (list == null) return null;
  final (type, attrs) = list;
  edit.set(
    index,
    line.withPath([...line.path, ...listFrames(doc, index, type, attrs)]).copyWith(inline: rest),
  );
  return here;
}

// The block a paragraph holding only `---` (as its third `-` is typed) or `$$ ` turns
// into, as the React editor's input rules do: a divider, or an empty equation. Null for
// anything else.
Map<String, Object?>? typedBlock(EditorDocument doc, int index) {
  if (!_shortcutTakes(doc, index)) return null;
  return switch (doc[index].text) {
    '---' => const {'type': 'horizontalRule'},
    r'$$ ' => const {
      'type': 'blockMath',
      'attrs': {'latex': ''},
    },
    _ => null,
  };
}

// The list and item frames that make line `index` an item of a `type` list, joining the
// list of that kind right above; `attrs` is a task's `checked` or a list's `start`.
List<Frame> listFrames(EditorDocument doc, int index, String type, [Map<String, Object?>? attrs]) {
  final frame =
      _joinableList(doc, index, type) ??
      Frame(type, type == 'orderedList' && (attrs?['start'] ?? 1) != 1 ? attrs : null);
  final item = Frame(
    type == 'taskList' ? 'taskItem' : 'listItem',
    type == 'taskList' ? (attrs ?? const {'checked': false}) : null,
  );
  return [frame, item];
}

// The list of `type` ending right above line `index`, in the same containers, which a new
// item there joins (Markdown reads touching lists of one kind as one).
Frame? _joinableList(EditorDocument doc, int index, String type) {
  if (index == 0) return null;
  final path = doc[index].path;
  final above = doc[index - 1].path;
  if (above.length <= path.length + 1) return null;
  for (var depth = 0; depth < path.length; depth++) {
    if (!identical(above[depth], path[depth])) return null;
  }
  final list = above[path.length];
  return list.isList && list.type == type ? list : null;
}
