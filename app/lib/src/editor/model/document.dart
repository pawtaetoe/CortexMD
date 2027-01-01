// The page's body as the editor holds it: md-codec's document (Tiptap JSON) flattened into
// lines, and back. Unchanged lines and containers write back the nodes they were read from.
import 'inline.dart';
import 'line.dart';

class EditorDocument {
  EditorDocument(List<Line> lines) : lines = lines.isEmpty ? [] : lines {
    _nextId = lines.fold(0, (top, line) => line.id > top ? line.id : top) + 1;
    if (this.lines.isEmpty) this.lines.add(newLine(LineKind.paragraph, const []));
  }

  // Lines from a Tiptap `doc` node; a body with no blocks gets one empty paragraph.
  factory EditorDocument.fromJson(Map<String, Object?> doc) {
    final lines = <Line>[];
    void walk(List<Object?> nodes, List<Frame> path) {
      for (final raw in nodes) {
        final node = (raw! as Map).cast<String, Object?>();
        if (isFrameNode(node)) {
          final frame = Frame(
            node['type']! as String,
            (node['attrs'] as Map?)?.cast<String, Object?>(),
          );
          walk(node['content']! as List, [...path, frame]);
        } else {
          lines.add(Line.fromNode(lines.length + 1, node, path));
        }
      }
    }

    walk((doc['content'] as List?) ?? const [], const []);
    return EditorDocument(lines);
  }

  final List<Line> lines;
  late int _nextId;
  Map<int, int>? _index;

  int get length => lines.length;

  Line operator [](int index) => lines[index];

  // Whether the page is one line of text with nothing in it.
  bool get isBlank => length == 1 && lines.single.isText && lines.single.text.isEmpty;

  // A line with an id of its own.
  Line newLine(LineKind kind, List<Frame> path, {Map<String, Object?>? attrs, Inline? inline}) =>
      Line(id: _nextId++, kind: kind, path: path, attrs: attrs, inline: inline);

  // A block kept whole (`node`), with an id of its own.
  Line newAtom(Map<String, Object?> node, List<Frame> path) =>
      Line(id: _nextId++, kind: LineKind.atom, path: path, node: node);

  // `line` with an id of its own and `path`, for a copy.
  Line copyOf(Line line, List<Frame> path) => Line(
    id: _nextId++,
    kind: line.kind,
    path: path,
    attrs: line.attrs,
    inline: line.isText ? line.inline : null,
    node: line.node,
  );

  // `line` from another document (a paste), with an id of its own here, inside `prefix`.
  Line adopt(Line line, List<Frame> prefix) => copyOf(line, [...prefix, ...line.path]);

  // The line's index, or -1 when it is gone.
  int indexOf(int id) {
    final index = _index ??= {for (final (at, line) in lines.indexed) line.id: at};
    return index[id] ?? -1;
  }

  Line? byId(int id) {
    final at = indexOf(id);
    return at < 0 ? null : lines[at];
  }

  // Puts `inserted` in place of `count` lines from `index`.
  void splice(int index, int count, List<Line> inserted) {
    final sameIds =
        count == inserted.length &&
        [for (var i = 0; i < count; i++) lines[index + i].id == inserted[i].id]
            .every((same) => same);
    lines.replaceRange(index, index + count, inserted);
    if (!sameIds) _index = null;
  }

  // The nearest text line from `index` going `step` (+1 or -1), `index` itself included.
  int textLineFrom(int index, int step) {
    for (var at = index; at >= 0 && at < lines.length; at += step) {
      if (lines[at].isText) return at;
    }
    return -1;
  }

  Map<String, Object?> toJson() => {'type': 'doc', 'content': nodesOf(lines)};
}

// Tiptap nodes for `lines`, their containers rebuilt from the frames they share.
List<Map<String, Object?>> nodesOf(List<Line> lines, [int depth = 0]) {
  final out = <Map<String, Object?>>[];
  var at = 0;
  while (at < lines.length) {
    final line = lines[at];
    if (line.path.length <= depth) {
      out.add(line.toJson());
      at++;
      continue;
    }
    final frame = line.path[depth];
    var end = at + 1;
    while (end < lines.length &&
        lines[end].path.length > depth &&
        identical(lines[end].path[depth], frame)) {
      end++;
    }
    out.add(frame.toJson(nodesOf(lines.sublist(at, end), depth + 1)));
    at = end;
  }
  return out;
}
