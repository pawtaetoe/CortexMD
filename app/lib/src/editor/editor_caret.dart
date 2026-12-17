// The pointer and the caret: positions under a drag, moves by character and visual line.
part of 'editor_controller.dart';

extension EditorCaret on EditorController {
  // ---- Pointer ----

  // The text position under `global`, in the nearest built text line.
  DocPosition? positionAt(Offset global) {
    LineHandle? nearest;
    var distance = double.infinity;
    for (final handle in _handles.values) {
      final render = handle.render;
      if (render == null) continue;
      final top = render.localToGlobal(Offset.zero).dy;
      final bottom = top + render.size.height;
      final away = global.dy < top
          ? top - global.dy
          : (global.dy > bottom ? global.dy - bottom : 0.0);
      if (away < distance) {
        distance = away;
        nearest = handle;
      }
    }
    if (nearest == null) return null;
    return DocPosition(nearest.lineId, nearest.render!.getPositionForPoint(global).offset);
  }

  void dragStarted(DocPosition at) => _dragAnchor = at;

  void dragEnded() => _dragAnchor = null;

  // A drag from one line reaching `global`; true when it reached another line, which this
  // then selects across.
  bool dragged(Offset global) {
    final anchor = _dragAnchor;
    final to = anchor == null ? null : positionAt(global);
    if (anchor == null || to == null || to.line == anchor.line) return false;
    setSelection(DocSelection(anchor, to));
    return true;
  }

  // ---- Caret motion ----

  // `from` moved by one character (`step` -1 or 1), into the next text line at an edge.
  DocPosition? stepped(DocPosition from, int step) {
    final index = _doc.indexOf(from.line);
    final text = _doc[index].text;
    if (step < 0 && from.offset > 0) {
      final wide = from.offset > 1 && _isLowSurrogate(text.codeUnitAt(from.offset - 1));
      return DocPosition(from.line, from.offset - (wide ? 2 : 1));
    }
    if (step > 0 && from.offset < text.length) {
      final wide = from.offset < text.length - 1 && _isHighSurrogate(text.codeUnitAt(from.offset));
      return DocPosition(from.line, from.offset + (wide ? 2 : 1));
    }
    final next = _shownTextLineFrom(index + step, step);
    if (next < 0) return null;
    return DocPosition(_doc[next].id, step < 0 ? _doc[next].length : 0);
  }

  // The nearest text line from `index` going `step`, past those in closed toggles.
  int _shownTextLineFrom(int index, int step) {
    for (
      var at = _doc.textLineFrom(index, step);
      at >= 0;
      at = _doc.textLineFrom(at + step, step)
    ) {
      if (!_shapes[at].hidden) return at;
    }
    return -1;
  }

  static bool _isHighSurrogate(int unit) => unit >= 0xD800 && unit <= 0xDBFF;

  static bool _isLowSurrogate(int unit) => unit >= 0xDC00 && unit <= 0xDFFF;

  // Whether the caret at `offset` of line `id` has another visual line above (`step` -1)
  // or below (1) it in the same line.
  bool hasVisualLine(int id, int offset, int step) {
    final render = _handles[id]?.render;
    if (render == null) return false;
    final caret = render.getLocalRectForCaret(TextPosition(offset: offset));
    final half = render.preferredLineHeight / 2;
    return step < 0 ? caret.top > half : caret.bottom < render.size.height - half;
  }

  // `from` moved a visual line up (`step` -1) or down, keeping its x: within its line, or
  // into the nearest text line that way; null at the page's first or last line.
  DocPosition? vertical(DocPosition from, int step) {
    final render = _handles[from.line]?.render;
    if (render != null) {
      final caret = render.getLocalRectForCaret(TextPosition(offset: from.offset));
      final x = _goalX ??= render.localToGlobal(caret.center).dx;
      if (hasVisualLine(from.line, from.offset, step)) {
        final y = step < 0
            ? caret.top - render.preferredLineHeight / 2
            : caret.bottom + render.preferredLineHeight / 2;
        final position = render.getPositionForPoint(
          Offset(x, render.localToGlobal(Offset(0, y)).dy),
        );
        return DocPosition(from.line, position.offset);
      }
    }
    final index = _doc.indexOf(from.line);
    final next = _shownTextLineFrom(index + step, step);
    if (next < 0) return null;
    final line = _doc[next];
    final target = _handles[line.id]?.render;
    final x = _goalX;
    if (target == null || x == null) return DocPosition(line.id, step < 0 ? line.length : 0);
    final edge = target.getLocalRectForCaret(TextPosition(offset: step < 0 ? line.length : 0));
    final position = target.getPositionForPoint(Offset(x, target.localToGlobal(edge.center).dy));
    return DocPosition(line.id, position.offset);
  }

  // Moves the caret to `to` keeping the x for further up and down moves.
  void moveCaret(DocPosition to) {
    final goal = _goalX;
    setSelection(DocSelection.collapsed(to));
    _goalX = goal;
    reveal(to.line);
  }

  void forgetGoal() => _goalX = null;
}
