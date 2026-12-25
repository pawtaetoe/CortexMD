// How each line looks apart from its text: its block type, list marker and nesting, and
// the quote and callout bars around it. Worked out for all lines after a structural
// change, so only rows whose shape changed rebuild; typing never changes one.
import 'package:flutter/foundation.dart';

import 'model/document.dart';
import 'model/edits.dart';
import 'model/folds.dart';
import 'model/line.dart';

enum Marker { none, bullet, number, task }

// A quote's or callout's bar down a line's left; `callout` names the callout's kind.
@immutable
class Rail {
  const Rail(this.frame);

  final Frame frame;

  String? get callout => frame.type == 'callout' ? (frame.attrs?['kind'] as String? ?? '') : null;

  @override
  bool operator ==(Object other) => other is Rail && identical(other.frame, frame);

  @override
  int get hashCode => identityHashCode(frame);
}

@immutable
class LineShape {
  const LineShape({
    required this.kind,
    required this.level,
    required this.language,
    required this.source,
    required this.atom,
    required this.indent,
    required this.marker,
    required this.number,
    required this.item,
    required this.rails,
    required this.joinedAbove,
    required this.joinedBelow,
    required this.calloutTitle,
    required this.gapAbove,
    this.toggle,
    this.open = false,
    this.hidden = false,
    this.foldable = false,
    this.folded = false,
  });

  final LineKind kind;
  // A heading's level.
  final int level;
  // A code block's language, and whether it shows Markdown too deep or wide to lay out.
  final String language;
  final bool source;
  // An atom's node.
  final Map<String, Object?>? atom;
  // How many lists hold the line.
  final int indent;
  final Marker marker;
  final int number;
  // The list item whose first line this is, for its marker (a task's tick).
  final Frame? item;
  final List<Rail> rails;
  // Whether the line above and below sit in the same quotes and callouts, so bars join.
  final bool joinedAbove;
  final bool joinedBelow;
  // The title over a callout's first line.
  final String? calloutTitle;
  // Space above, in ems of the body size.
  final double gapAbove;
  // The toggle whose summary this is, and whether it is open.
  final Frame? toggle;
  final bool open;
  // In the body of a closed toggle, or a folded heading's section.
  final bool hidden;
  // An H1–H3 whose section folds, and whether it is folded.
  final bool foldable;
  final bool folded;

  bool get checked => item?.attrs?['checked'] == true;

  bool get quoted => rails.isNotEmpty && rails.every((rail) => rail.callout == null);

  @override
  bool operator ==(Object other) =>
      other is LineShape &&
      other.kind == kind &&
      other.level == level &&
      other.language == language &&
      other.source == source &&
      identical(other.atom, atom) &&
      other.indent == indent &&
      other.marker == marker &&
      other.number == number &&
      identical(other.item, item) &&
      listEquals(other.rails, rails) &&
      other.joinedAbove == joinedAbove &&
      other.joinedBelow == joinedBelow &&
      other.calloutTitle == calloutTitle &&
      other.gapAbove == gapAbove &&
      identical(other.toggle, toggle) &&
      other.open == open &&
      other.hidden == hidden &&
      other.foldable == foldable &&
      other.folded == folded;

  @override
  int get hashCode => Object.hash(kind, level, indent, marker, number, rails.length, gapAbove);
}

double _gapAbove(Line line, bool listLine) {
  if (line.kind == LineKind.heading) return 1.4;
  if (listLine) return 0.25;
  if (line.kind == LineKind.atom && line.node?['type'] == 'horizontalRule') return 1.5;
  return 0.75;
}

// The shapes of all `doc`'s lines, in order; toggles in `open` show their bodies, and the
// headings at lines `folded` hide their sections.
List<LineShape> shapesOf(EditorDocument doc, Set<Frame> open, {Set<int> folded = const {}}) {
  final shapes = <LineShape>[];
  // Lines before this are in a folded section.
  var foldedUntil = 0;
  // Items seen per ordered list, for numbers.
  final counts = <Frame, int>{};
  List<Rail> railsOf(Line line) => [
    for (final frame in line.path)
      if (frame.isQuote) Rail(frame),
  ];
  List<Rail>? previousRails;
  for (var at = 0; at < doc.length; at++) {
    final line = doc[at];
    final rails = railsOf(line);
    final depth = line.itemDepth;
    final item = depth >= 0 && startsFrame(doc, at, depth) ? line.path[depth] : null;
    final list = item == null ? null : line.path[depth - 1];
    var number = 0;
    if (list != null && list.type == 'orderedList') {
      final start = (list.attrs?['start'] as num?)?.toInt() ?? 1;
      number = start + (counts[list] ?? 0);
      counts[list] = (counts[list] ?? 0) + 1;
    }
    final callout = rails.isEmpty ? null : rails.last.frame;
    final next = at + 1 < doc.length ? railsOf(doc[at + 1]) : null;
    final joinedAbove =
        rails.isNotEmpty && previousRails != null && listEquals(rails, previousRails);
    final foldedAway = at < foldedUntil;
    final foldable = canFold(doc, at);
    final isFolded = foldable && folded.contains(line.id);
    if (isFolded && !foldedAway) foldedUntil = sectionEnd(doc, at);
    shapes.add(
      LineShape(
        kind: line.kind,
        level: line.level,
        language: (line.attrs?['language'] as String?) ?? '',
        source: line.isSource,
        atom: line.node,
        indent: line.path.where((frame) => frame.isList || frame.isToggleBody).length,
        marker: switch (list?.type) {
          'bulletList' => Marker.bullet,
          'orderedList' => Marker.number,
          'taskList' => Marker.task,
          _ => Marker.none,
        },
        number: number,
        item: item,
        rails: rails,
        joinedAbove: joinedAbove,
        joinedBelow: rails.isNotEmpty && next != null && listEquals(rails, next),
        calloutTitle:
            callout != null &&
                callout.type == 'callout' &&
                startsFrame(doc, at, line.path.lastIndexWhere((frame) => identical(frame, callout)))
            ? (callout.attrs?['title'] as String? ?? '')
            : null,
        gapAbove: at == 0 ? 0 : _gapAbove(line, depth >= 0),
        toggle: line.isSummary ? line.path.last : null,
        open: line.isSummary && open.contains(line.path.last),
        hidden:
            foldedAway ||
            line.path.indexed.any(
              (part) =>
                  part.$2.isToggleBody && part.$1 > 0 && !open.contains(line.path[part.$1 - 1]),
            ),
        foldable: foldable,
        folded: isFolded,
      ),
    );
    previousRails = rails;
  }
  return shapes;
}
