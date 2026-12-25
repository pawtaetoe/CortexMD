// The editor's rows: each line is one text block (paragraph, heading, code) or one block
// kept whole (an atom: table, math, embed, divider, Mermaid), edited by its own widget,
// with the containers holding it (quotes, callouts, lists, items, toggles) as its path.
import 'package:flutter/foundation.dart';

import 'inline.dart';

enum LineKind { paragraph, heading, code, atom }

// A quote, callout, list or list item. Lines in one container share its Frame object, so
// identity, not equality, says which lines it holds.
class Frame {
  Frame(this.type, [this.attrs]);

  // A new, empty container like this one: an item of the same kind, unchecked.
  Frame sibling() => Frame(type, type == 'taskItem' ? const {'checked': false} : null);

  final String type;
  final Map<String, Object?>? attrs;

  bool get isList => type == 'bulletList' || type == 'orderedList' || type == 'taskList';

  bool get isItem => type == 'listItem' || type == 'taskItem';

  bool get isQuote => type == 'blockquote' || type == 'callout';

  // A toggle: its summary line sits right in it, its body in a `detailsContent` frame.
  bool get isToggle => type == 'details';

  bool get isToggleBody => type == 'detailsContent';

  Map<String, Object?> toJson(List<Map<String, Object?>> content) => {
    'type': type,
    'attrs': ?attrs,
    'content': isToggle ? _toggleContent(content) : content,
  };
}

// A toggle's summary then its body, whatever edits left in it: the first line is the
// summary, stray lines join the body, and an empty body gets a paragraph (md-codec's form).
List<Map<String, Object?>> _toggleContent(List<Map<String, Object?>> content) {
  final first = content.firstOrNull;
  final hasSummary = first != null && first['type'] != 'detailsContent';
  final body = <Object?>[
    for (final node in content.skip(hasSummary ? 1 : 0))
      if (node['type'] == 'detailsContent') ...(node['content'] as List? ?? const []) else node,
  ];
  return [
    {'type': 'detailsSummary', 'content': ?(hasSummary ? first['content'] : null)},
    {
      'type': 'detailsContent',
      'content': body.isEmpty
          ? [
              {'type': 'paragraph'},
            ]
          : body,
    },
  ];
}

const _frameTypes = {
  'blockquote',
  'callout',
  'bulletList',
  'orderedList',
  'taskList',
  'listItem',
  'taskItem',
  'details',
  'detailsContent',
};

// Whether `node` opens into lines: a container with something in it.
bool isFrameNode(Map<String, Object?> node) =>
    _frameTypes.contains(node['type']) && ((node['content'] as List?)?.isNotEmpty ?? false);

@immutable
class Line {
  Line({
    required this.id,
    required this.kind,
    required this.path,
    this.attrs,
    Inline? inline,
    this.node,
    this.source,
  }) : inline = inline ?? Inline.empty;

  // A text line read from a paragraph, heading or code block node, or an atom of any other.
  factory Line.fromNode(int id, Map<String, Object?> node, List<Frame> path) {
    final content = node['content'] as List?;
    final attrs = (node['attrs'] as Map?)?.cast<String, Object?>();
    return switch (node['type']) {
      'paragraph' || 'detailsSummary' => Line(
        id: id,
        kind: LineKind.paragraph,
        path: path,
        inline: Inline.fromJson(content),
        source: node,
      ),
      'heading' => Line(
        id: id,
        kind: LineKind.heading,
        path: path,
        attrs: attrs,
        inline: Inline.fromJson(content),
        source: node,
      ),
      'codeBlock' when attrs?['language'] != 'mermaid' => Line(
        id: id,
        kind: LineKind.code,
        path: path,
        attrs: attrs,
        inline: Inline.plain(Inline.fromJson(content).text),
        source: node,
      ),
      _ => Line(id: id, kind: LineKind.atom, path: path, node: node),
    };
  }

  final int id;
  final LineKind kind;
  final List<Frame> path;
  // A heading's `level`, a code block's `language` and `source`.
  final Map<String, Object?>? attrs;
  // Empty for an atom.
  final Inline inline;
  // An atom's whole node.
  final Map<String, Object?>? node;
  // The node as read, written back as it was while the line is unchanged.
  final Map<String, Object?>? source;

  bool get isText => kind != LineKind.atom;

  // Markdown too much to show, which md-codec saves as it is: as any other text, its links
  // would be saved as plain text.
  bool get isSource => attrs?['source'] == true;

  String get text => inline.text;

  // Atoms count as one position, so a selection can hold them whole.
  int get length => isText ? inline.length : 0;

  int get level => (attrs?['level'] as num?)?.toInt() ?? 1;

  // The innermost list item holding the line, and its depth in the path.
  int get itemDepth => path.lastIndexWhere((frame) => frame.isItem);

  // This line with new text, type or attributes, as a changed line; a new type takes only
  // the attributes given, and code holds links and equations as their Markdown.
  Line copyWith({LineKind? kind, Map<String, Object?>? attrs, Inline? inline}) {
    final to = kind ?? this.kind;
    final text = inline ?? this.inline;
    return Line(
      id: id,
      kind: to,
      path: path,
      attrs: to == this.kind ? attrs ?? this.attrs : attrs,
      inline: to == LineKind.code ? Inline.plain(text.asCode) : text,
      node: node,
    );
  }

  // A toggle's summary: the line right inside its `details` frame.
  bool get isSummary => path.isNotEmpty && path.last.isToggle;

  // This atom with a new node, as a changed line.
  Line withNode(Map<String, Object?> node) => Line(id: id, kind: kind, path: path, node: node);

  // This line, unchanged, in other containers; a summary out of its toggle is a paragraph.
  Line withPath(List<Frame> path) => Line(
    id: id,
    kind: kind,
    path: path,
    attrs: attrs,
    inline: inline,
    node: node,
    source: source?['type'] == 'detailsSummary' && !(path.lastOrNull?.isToggle ?? false)
        ? null
        : source,
  );

  Map<String, Object?> toJson() {
    if (source case final source?) return source;
    final content = inline.isEmpty ? null : inline.toJson();
    return switch (kind) {
      LineKind.paragraph => {'type': 'paragraph', 'content': ?content},
      LineKind.heading => {
        'type': 'heading',
        'attrs': attrs ?? const {'level': 1},
        'content': ?content,
      },
      LineKind.code => {
        'type': 'codeBlock',
        'attrs': attrs ?? const {'language': null},
        'content': ?content,
      },
      LineKind.atom => node!,
    };
  }
}
