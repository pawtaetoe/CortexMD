// The editor's selection, held in the model across lines: each line shows its own slice,
// and one focused line takes the input.
import 'dart:math' as math;

import 'package:flutter/services.dart';

import 'document.dart';

// A place in the text of the line with id `line`.
class DocPosition {
  const DocPosition(this.line, this.offset);

  final int line;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is DocPosition && other.line == line && other.offset == offset;

  @override
  int get hashCode => Object.hash(line, offset);

  @override
  String toString() => 'DocPosition($line, $offset)';
}

class DocSelection {
  const DocSelection(this.base, this.extent);

  DocSelection.collapsed(DocPosition at) : this(at, at);

  DocSelection.inLine(int line, TextSelection selection)
    : this(DocPosition(line, selection.baseOffset), DocPosition(line, selection.extentOffset));

  final DocPosition base;
  final DocPosition extent;

  bool get isCollapsed => base == extent;

  // Whether it spans more than one line.
  bool get isCrossLine => base.line != extent.line;

  @override
  bool operator ==(Object other) =>
      other is DocSelection && other.base == base && other.extent == extent;

  @override
  int get hashCode => Object.hash(base, extent);

  @override
  String toString() => 'DocSelection($base → $extent)';
}

// A selection in document order: line indexes and offsets.
class OrderedRange {
  const OrderedRange(this.startLine, this.startOffset, this.endLine, this.endOffset, this.forward);

  // `selection` in `doc`; null when a line it names is gone.
  static OrderedRange? of(EditorDocument doc, DocSelection selection) {
    final base = doc.indexOf(selection.base.line);
    final extent = doc.indexOf(selection.extent.line);
    if (base < 0 || extent < 0) return null;
    final forward =
        base < extent || (base == extent && selection.base.offset <= selection.extent.offset);
    return forward
        ? OrderedRange(base, selection.base.offset, extent, selection.extent.offset, true)
        : OrderedRange(extent, selection.extent.offset, base, selection.base.offset, false);
  }

  final int startLine;
  final int startOffset;
  final int endLine;
  final int endOffset;
  final bool forward;

  bool contains(int line) => line >= startLine && line <= endLine;

  // The part of line `index` (of `length` characters) inside, in the selection's direction;
  // null outside it.
  TextSelection? sliceOf(int index, int length) {
    if (!contains(index)) return null;
    final from = index == startLine ? startOffset : 0;
    final to = index == endLine ? endOffset : length;
    return forward
        ? TextSelection(baseOffset: from, extentOffset: to)
        : TextSelection(baseOffset: to, extentOffset: from);
  }
}

// Where the lines of `from` stand in `next`, another version of the page.
class MovedLines {
  MovedLines(this.from, this.next) {
    final shorter = math.min(from.length, next.length);
    while (_above < shorter && _same(_above, _above)) {
      _above++;
    }
    while (_below < shorter - _above && _same(from.length - 1 - _below, next.length - 1 - _below)) {
      _below++;
    }
  }

  final EditorDocument from;
  final EditorDocument next;
  // How many lines read the same at both starts, then at both ends.
  var _above = 0;
  var _below = 0;

  bool _same(int at, int to) => from[at].kind == next[to].kind && from[at].text == next[to].text;

  // Where lines `first` to `last` start now: those before the first line that differs or after
  // the last, or else the only ones that read the same. Null when they changed, or more than
  // one run of lines could be them.
  int? startOf(int first, int last) {
    if (last < _above) return first;
    if (first >= from.length - _below) return first + next.length - from.length;
    final span = last - first;
    int? found;
    for (var start = _above; start + span < next.length - _below; start++) {
      var at = 0;
      while (at <= span && _same(first + at, start + at)) {
        at++;
      }
      if (at <= span) continue;
      if (found != null) return null;
      found = start;
    }
    return found;
  }

  // `range` over the same lines; null when `startOf` finds none.
  DocSelection? selectionOf(OrderedRange range) {
    final start = startOf(range.startLine, range.endLine);
    if (start == null) return null;
    final first = DocPosition(next[start].id, range.startOffset);
    final last = DocPosition(next[start + range.endLine - range.startLine].id, range.endOffset);
    return range.forward ? DocSelection(first, last) : DocSelection(last, first);
  }
}
