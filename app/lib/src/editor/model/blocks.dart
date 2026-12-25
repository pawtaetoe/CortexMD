// Changes to whole blocks, from the slash menu, the block menu and drags: turning a line
// into another kind of block, putting a new block in, and moving, copying or deleting one.
// A block is a toggle from its summary, a list item from its first line, or else one line.
import 'package:flutter/foundation.dart';

import 'document.dart';
import 'edits.dart';
import 'line.dart';
import 'selection.dart';

// What a text line can be turned into (the React app's TURN_INTO_IDS); headings 4 to 6
// only from the keyboard, as in the React app.
enum BlockType {
  text,
  heading1,
  heading2,
  heading3,
  heading4,
  heading5,
  heading6,
  bulletList,
  orderedList,
  taskList,
  toggle,
  quote,
  callout,
  code,
}

// The headings by level, 1 to 6.
const headingTypes = [
  BlockType.heading1,
  BlockType.heading2,
  BlockType.heading3,
  BlockType.heading4,
  BlockType.heading5,
  BlockType.heading6,
];

const calloutKinds = ['INFO', 'TIP', 'WARNING', 'ERROR'];

// The lines of the block at line `index`, [start, end), and the depth in its first line's
// path where its own containers start (those before it hold it).
@immutable
class BlockSpan {
  const BlockSpan(this.start, this.end, this.depth);

  final int start;
  final int end;
  final int depth;

  int get count => end - start;
}

BlockSpan blockAt(EditorDocument doc, int index) {
  final line = doc[index];
  if (line.isSummary) {
    final depth = line.path.length - 1;
    return BlockSpan(index, frameEnd(doc, index, depth), depth);
  }
  final item = line.itemDepth;
  if (item >= 1 && startsFrame(doc, index, item)) {
    return BlockSpan(index, frameEnd(doc, index, item), item - 1);
  }
  return BlockSpan(index, index + 1, line.path.length);
}

String? _listTypeOf(BlockType type) => switch (type) {
  BlockType.bulletList => 'bulletList',
  BlockType.orderedList => 'orderedList',
  BlockType.taskList => 'taskList',
  _ => null,
};

// The kind of block text line `index` is now, for the menus to tick.
BlockType blockTypeOf(EditorDocument doc, int index) {
  final line = doc[index];
  if (line.isSummary) return BlockType.toggle;
  final item = line.itemDepth;
  if (item >= 1 && startsFrame(doc, index, item)) {
    return switch (line.path[item - 1].type) {
      'orderedList' => BlockType.orderedList,
      'taskList' => BlockType.taskList,
      _ => BlockType.bulletList,
    };
  }
  return switch (line.kind) {
    LineKind.heading => headingTypes[line.level.clamp(1, 6) - 1],
    LineKind.code => BlockType.code,
    _ when line.path.isNotEmpty && line.path.last.type == 'callout' => BlockType.callout,
    _ when line.path.isNotEmpty && line.path.last.type == 'blockquote' => BlockType.quote,
    _ => BlockType.text,
  };
}

// Whether line `index` can turn into `to`: a source block only goes in a quote or callout.
bool canTurnInto(EditorDocument doc, int index, BlockType to) =>
    !doc[index].isSource || to == BlockType.quote || to == BlockType.callout;

// Turns text line `index` into a block of type `to`, out of the toggle or list item it
// heads first; the caret stays at `offset`. Null when it is that already.
DocPosition? turnInto(Edit edit, int index, BlockType to, int offset) {
  final doc = edit.doc;
  if (!doc[index].isText || blockTypeOf(doc, index) == to) return null;
  if (!canTurnInto(doc, index, to)) return null;
  if (doc[index].isSummary) unwrapToggle(edit, index);
  final item = doc[index].itemDepth;
  if (item >= 1 && startsFrame(doc, index, item)) liftItem(edit, index);
  // A quote or callout turned into the other, rather than nested in it; into text, out of it.
  final last = doc[index].path.lastOrNull;
  if (last != null &&
      last.isQuote &&
      (to == BlockType.quote || to == BlockType.callout || to == BlockType.text)) {
    edit.set(index, doc[index].withPath(doc[index].path.sublist(0, doc[index].path.length - 1)));
  }
  final line = doc[index];
  final paragraph = line.copyWith(kind: LineKind.paragraph);
  final quoted = line.isSource ? line : paragraph;
  final listType = _listTypeOf(to);
  final changed = switch (to) {
    BlockType.text => paragraph,
    BlockType.heading1 ||
    BlockType.heading2 ||
    BlockType.heading3 ||
    BlockType.heading4 ||
    BlockType.heading5 ||
    BlockType.heading6 => line.copyWith(
      kind: LineKind.heading,
      attrs: {'level': headingTypes.indexOf(to) + 1},
    ),
    BlockType.code => line.copyWith(kind: LineKind.code, attrs: const {'language': null}),
    BlockType.quote => quoted.withPath([...line.path, Frame('blockquote')]),
    BlockType.callout => quoted.withPath([
      ...line.path,
      Frame('callout', const {'kind': 'INFO', 'title': ''}),
    ]),
    BlockType.toggle => paragraph.withPath([
      ...line.path,
      Frame('details', const {'open': false}),
    ]),
    _ => paragraph.withPath([...line.path, ...listFrames(doc, index, listType!)]),
  };
  if (to == BlockType.toggle) {
    final body = doc.newLine(LineKind.paragraph, [...changed.path, Frame('detailsContent')]);
    edit.splice(index, 1, [changed, body]);
  } else {
    edit.set(index, changed);
  }
  final caret = to == BlockType.code ? line.inline.slice(0, offset).asCode.length : offset;
  return DocPosition(line.id, caret.clamp(0, changed.length));
}

// Puts block `node` in at line `index`: in place of an empty paragraph, which then follows
// it to type on; else after the line, with an empty paragraph after it. The new line's id.
int insertAtom(Edit edit, int index, Map<String, Object?> node) {
  final doc = edit.doc;
  final line = doc[index];
  final atom = doc.newAtom(node, line.path);
  if (line.kind == LineKind.paragraph && line.text.isEmpty) {
    edit.splice(index, 1, [atom, line]);
  } else {
    edit.splice(index + 1, 0, [atom, doc.newLine(LineKind.paragraph, line.path)]);
  }
  return atom.id;
}

// Fresh copies of a block's own containers, so it never merges with the ones it left.
List<Frame> Function(Line line) _renewer(int depth, List<Frame> container, Frame? list) {
  final fresh = Map<Frame, Frame>.identity();
  return (line) => [
    ...container,
    for (final (at, frame) in line.path.sublist(depth).indexed)
      at == 0 && list != null
          ? list
          : fresh.putIfAbsent(frame, () => Frame(frame.type, frame.attrs)),
  ];
}

// The list a moved or copied block joins at `target`: the target's own list when both are
// items of the same kind.
Frame? _sharedList(Line moving, BlockSpan span, Line target, BlockSpan at) {
  if (span.depth >= moving.path.length || at.depth >= target.path.length) return null;
  final own = moving.path[span.depth];
  final there = target.path[at.depth];
  return own.isList && there.isList && own.type == there.type ? there : null;
}

// Moves the block at line `from` before or after the block at line `to`, into the
// containers holding that one; the moved block's first line, or null when it can't.
int? moveBlock(Edit edit, int from, int to, {required bool after}) {
  final doc = edit.doc;
  final span = blockAt(doc, from);
  final target = blockAt(doc, to);
  if (to >= span.start && to < span.end) return null;
  final insertAt = after ? target.end : target.start;
  if (insertAt == span.start || insertAt == span.end) {
    // Already there, unless it moves into other containers.
    final container = doc[target.start].path.sublist(0, target.depth);
    if (listEquals(container, doc[span.start].path.sublist(0, span.depth))) return null;
  }
  final targetLine = doc[target.start];
  final renew = _renewer(
    span.depth,
    targetLine.path.sublist(0, target.depth),
    _sharedList(doc[span.start], span, targetLine, target),
  );
  final moved = [for (var at = span.start; at < span.end; at++) doc[at].withPath(renew(doc[at]))];
  edit.splice(span.start, span.count, const []);
  edit.splice(insertAt > span.start ? insertAt - span.count : insertAt, 0, moved);
  return moved.first.id;
}

// Moves the block at line `index` past the block before it (`step` -1) or after it (1).
int? moveBlockBy(Edit edit, int index, int step) {
  final doc = edit.doc;
  final span = blockAt(doc, index);
  if (step > 0) {
    return span.end < doc.length ? moveBlock(edit, index, span.end, after: true) : null;
  }
  if (span.start == 0) return null;
  // The nearest block ending right where this one starts, in the same containers.
  final container = doc[span.start].path.sublist(0, span.depth);
  for (var at = span.start - 1; at >= 0; at--) {
    final before = blockAt(doc, at);
    if (before.end == span.start &&
        listEquals(
          doc[at].path.sublist(0, before.depth.clamp(0, doc[at].path.length)),
          container,
        )) {
      return moveBlock(edit, index, at, after: false);
    }
  }
  return moveBlock(edit, index, span.start - 1, after: false);
}

// A copy of the block at line `index` right after it; the copy's first line.
int duplicateBlock(Edit edit, int index) {
  final doc = edit.doc;
  final span = blockAt(doc, index);
  final first = doc[span.start];
  final list = span.depth < first.path.length && first.path[span.depth].isList
      ? first.path[span.depth]
      : null;
  final renew = _renewer(span.depth, first.path.sublist(0, span.depth), list);
  final copies = [
    for (var at = span.start; at < span.end; at++) doc.copyOf(doc[at], renew(doc[at])),
  ];
  edit.splice(span.end, 0, copies);
  return copies.first.id;
}

// Deletes the block at line `index`; an empty paragraph stays when it was the only one.
// Where the caret goes.
DocPosition deleteBlock(Edit edit, int index) {
  final span = blockAt(edit.doc, index);
  return deleteLines(edit, span.start, span.end);
}

// Deletes lines [start, end), as whole blocks; an empty paragraph stays when they were all
// the page held. Where the caret goes.
DocPosition deleteLines(Edit edit, int start, int end) {
  final doc = edit.doc;
  if (end - start == doc.length) {
    final empty = doc.newLine(LineKind.paragraph, const []);
    edit.splice(0, end - start, [empty]);
    return DocPosition(empty.id, 0);
  }
  edit.splice(start, end - start, const []);
  final next = doc.textLineFrom(start.clamp(0, doc.length - 1), 1);
  final at = next >= 0 ? next : doc.textLineFrom(doc.length - 1, -1);
  if (at >= 0) return DocPosition(doc[at].id, 0);
  final empty = doc.newLine(LineKind.paragraph, const []);
  edit.splice(doc.length, 0, [empty]);
  return DocPosition(empty.id, 0);
}

// The lines of the block at line `index`.
List<Line> blockLines(EditorDocument doc, int index) {
  final span = blockAt(doc, index);
  return doc.lines.sublist(span.start, span.end);
}
