// A diff as one flat list of rows (Phase D): a file's header, its hunks' headers and one row
// per line, with the line comments, pending comments and the open comment box set in under
// the line they belong to. The view builds only the rows on screen, so a 5,000-line diff costs
// what a screenful does.
import '../rust/api/github_code.dart';
import '../rust/api/github_pulls.dart';

// A file with more rows than this folds behind "Load diff".
const diffFoldLines = 400;

// GitHub's names for the old and the new side of a diff.
const sideLeft = 'LEFT';
const sideRight = 'RIGHT';

// One line, or a range of lines, on one side of one file: where a comment goes.
class LineSpan {
  const LineSpan(this.path, this.side, this.from, this.to);

  final String path;
  final String side;
  final int from;
  final int to;

  bool get isRange => from != to;

  bool covers(String path, String side, int line) =>
      path == this.path && side == this.side && line >= from && line <= to;

  NewLineComment commentOf(String body) => NewLineComment(
    path: path,
    line: to,
    side: side,
    startLine: isRange ? from : null,
    startSide: isRange ? side : null,
    body: body,
  );

  @override
  bool operator ==(Object other) =>
      other is LineSpan &&
      other.path == path &&
      other.side == side &&
      other.from == from &&
      other.to == to;

  @override
  int get hashCode => Object.hash(path, side, from, to);
}

// The lines `span` covers, or null when the diff doesn't show them all.
String? codeAt(List<DiffFile> files, LineSpan span) {
  final lines = [for (final (_, text) in _linesAt(files, span)) text];
  return lines.length == span.to - span.from + 1 ? lines.join('\n') : null;
}

// How many lines on each side tell a repeated line, such as `}`, from its twins.
const _aroundLines = 3;

// The lines `span` covers and those next to them, each with its place from the first; null when
// the diff doesn't show all it covers.
String? aroundAt(List<DiffFile> files, LineSpan span) => codeAt(files, span) == null
    ? null
    : [
        for (final (number, text) in _linesAt(files, span, _aroundLines))
          '${number - span.from} $text',
      ].join('\n');

// The numbers and words of `span`'s lines, with up to `more` on each side.
List<(int, String)> _linesAt(List<DiffFile> files, LineSpan span, [int more = 0]) => [
  for (final file in files)
    if (file.path == span.path)
      for (final hunk in file.hunks)
        for (final line in hunk.lines)
          if ((span.side == sideLeft ? line.old : line.new_) case final number?
              when number >= span.from - more && number <= span.to + more)
            (number, line.text),
];

// A line comment written for the review that isn't sent yet; `code` the lines it was written on,
// `around` those with the ones next to them.
class PendingComment {
  const PendingComment(this.id, this.span, this.body, [this.code = '', this.around = '']);

  final String id;
  final LineSpan span;
  final String body;
  final String code;
  final String around;
}

// What goes in among the lines: comments already on the pull request, those waiting for the
// review, those whose lines are gone, and the span a new comment is being written for.
class DiffNotes {
  const DiffNotes({
    this.comments = const [],
    this.pending = const [],
    this.unplaced = const [],
    this.composer,
  });

  static const none = DiffNotes();

  final List<LineComment> comments;
  final List<PendingComment> pending;
  final List<PendingComment> unplaced;
  final LineSpan? composer;
}

sealed class DiffItem {
  const DiffItem(this.key);

  // Stable across rebuilds, so a row keeps its state as others come and go.
  final String key;
}

class FileItem extends DiffItem {
  FileItem(this.file) : super('file:${file.path}');

  final DiffFile file;
}

// A file whose diff isn't shown, and why.
class NoticeItem extends DiffItem {
  NoticeItem(this.file, this.words) : super('notice:${file.path}');

  final DiffFile file;
  final String words;
}

// A long file's "Load diff".
class FoldItem extends DiffItem {
  FoldItem(this.file) : super('fold:${file.path}');

  final DiffFile file;
}

class HunkItem extends DiffItem {
  HunkItem(this.file, this.at, this.header) : super('hunk:${file.path}:$at');

  final DiffFile file;
  final int at;
  final String header;
}

class LineItem extends DiffItem {
  LineItem(this.file, this.line, this.hunk, this.at) : super('line:${file.path}:$hunk:$at');

  final DiffFile file;
  final CodeDiffLine line;
  final int hunk;
  final int at;
}

// A comment and the replies under it, root first.
class ThreadItem extends DiffItem {
  ThreadItem(this.path, this.comments) : super('thread:${comments.first.id}');

  final String path;
  final List<LineComment> comments;
}

class PendingItem extends DiffItem {
  PendingItem(this.pending) : super('pending:${pending.id}');

  final PendingComment pending;
}

// A comment whose lines the diff no longer has, over the files.
class UnplacedItem extends DiffItem {
  UnplacedItem(this.comment) : super('unplaced:${comment.id}');

  final PendingComment comment;
}

class ComposerItem extends DiffItem {
  ComposerItem(this.span) : super('composer:${span.path}:${span.side}:${span.from}:${span.to}');

  final LineSpan span;
}

String _anchor(String path, String side, int line) => '$path|$side|$line';

// The rows of `files`: `loaded` names the long files whose diff was asked for.
List<DiffItem> diffItems(List<DiffFile> files, Set<String> loaded, DiffNotes notes) {
  final threads = <String, List<ThreadItem>>{};
  final outdated = <String, List<ThreadItem>>{};
  final replies = <int, List<LineComment>>{};
  for (final comment in notes.comments) {
    if (comment.inReplyTo case final root?) (replies[root] ??= []).add(comment);
  }
  for (final comment in notes.comments) {
    if (comment.inReplyTo != null) continue;
    final thread = ThreadItem(comment.path, [comment, ...?replies[comment.id]]);
    final line = comment.line;
    if (line == null || comment.outdated) {
      (outdated[comment.path] ??= []).add(thread);
    } else {
      (threads[_anchor(comment.path, comment.side, line)] ??= []).add(thread);
    }
  }
  final waiting = <String, List<PendingItem>>{};
  for (final pending in notes.pending) {
    final span = pending.span;
    (waiting[_anchor(span.path, span.side, span.to)] ??= []).add(PendingItem(pending));
  }
  final composer = notes.composer;

  final items = <DiffItem>[for (final each in notes.unplaced) UnplacedItem(each)];
  void notesAt(String path, String side, int? line) {
    if (line == null) return;
    final anchor = _anchor(path, side, line);
    items
      ..addAll(threads[anchor] ?? const [])
      ..addAll(waiting[anchor] ?? const []);
    if (composer != null && composer.path == path && composer.side == side && composer.to == line) {
      items.add(ComposerItem(composer));
    }
  }

  for (final file in files) {
    items
      ..add(FileItem(file))
      ..addAll(outdated[file.path] ?? const []);
    if (file.binary) {
      items.add(NoticeItem(file, 'Binary file. It isn’t shown here.'));
      continue;
    }
    if (file.tooLarge) {
      items.add(NoticeItem(file, 'This diff is too large to show here.'));
      continue;
    }
    if (file.lineCount > diffFoldLines && !loaded.contains(file.path)) {
      items.add(FoldItem(file));
      continue;
    }
    for (final (hunk, each) in file.hunks.indexed) {
      items.add(HunkItem(file, hunk, each.header));
      for (final (at, line) in each.lines.indexed) {
        items.add(LineItem(file, line, hunk, at));
        // A del line has only an old number, an add only a new one; context has both.
        notesAt(file.path, sideRight, line.new_);
        notesAt(file.path, sideLeft, line.old);
      }
    }
  }
  return items;
}
