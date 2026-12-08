// Document-wide undo: every change is a transaction of line splices, recorded with the
// selection before and after; typing runs in one line join into one step.
import 'document.dart';
import 'line.dart';
import 'selection.dart';

// `inserted` put in place of `removed` at `index`.
class Step {
  const Step(this.index, this.removed, this.inserted);

  final int index;
  final List<Line> removed;
  final List<Line> inserted;

  Step get inverse => Step(index, inserted, removed);

  void apply(EditorDocument doc) => doc.splice(index, removed.length, inserted);
}

enum EditKind {
  // Text typed, or a composition committed, in one line.
  typing,
  // Anything else: splits, joins, nesting, marks, deletions across lines.
  other,
}

class Transaction {
  Transaction(this.steps, this.before, this.after, this.kind, this.at);

  final List<Step> steps;
  final DocSelection before;
  DocSelection after;
  final EditKind kind;
  // When it was last extended, for grouping typing.
  DateTime at;
}

// Pause after which typing starts a new undo step.
const typingGroup = Duration(milliseconds: 1000);
const _maxSteps = 500;

class History {
  final _undo = <Transaction>[];
  final _redo = <Transaction>[];

  bool get canUndo => _undo.isNotEmpty;

  bool get canRedo => _redo.isNotEmpty;

  // Records `done`, joining it to the last step when both are typing in the same line,
  // close in time, with the caret where the last left it.
  void record(Transaction done) {
    _redo.clear();
    final last = _undo.lastOrNull;
    if (last != null &&
        done.kind == EditKind.typing &&
        last.kind == EditKind.typing &&
        done.before == last.after &&
        done.at.difference(last.at) < typingGroup &&
        _sameLine(last, done)) {
      final first = last.steps.single;
      final next = done.steps.single;
      last.steps[0] = Step(first.index, first.removed, next.inserted);
      last
        ..after = done.after
        ..at = done.at;
      return;
    }
    _undo.add(done);
    if (_undo.length > _maxSteps) _undo.removeAt(0);
  }

  static bool _sameLine(Transaction a, Transaction b) =>
      a.steps.length == 1 &&
      b.steps.length == 1 &&
      a.steps.single.index == b.steps.single.index &&
      a.steps.single.inserted.length == 1 &&
      b.steps.single.removed.length == 1 &&
      a.steps.single.inserted.single.id == b.steps.single.removed.single.id;

  // Adds `done` to the last transaction, as text typed over a selection belongs with its
  // deletion.
  void extendLast(Transaction done) {
    final last = _undo.lastOrNull;
    if (last == null) return record(done);
    _redo.clear();
    last.steps.addAll(done.steps);
    last
      ..after = done.after
      ..at = done.at;
  }

  // Takes back the last transaction on `doc` and returns it; null with none.
  Transaction? undo(EditorDocument doc) {
    if (_undo.isEmpty) return null;
    final done = _undo.removeLast();
    for (final step in done.steps.reversed) {
      step.inverse.apply(doc);
    }
    _redo.add(done);
    return done;
  }

  Transaction? redo(EditorDocument doc) {
    if (_redo.isEmpty) return null;
    final undone = _redo.removeLast();
    for (final step in undone.steps) {
      step.apply(doc);
    }
    _undo.add(undone);
    return undone;
  }

  // Forgets everything, as the document was replaced from disk.
  void clear() {
    _undo.clear();
    _redo.clear();
  }
}
