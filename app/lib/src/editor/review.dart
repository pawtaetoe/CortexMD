// A page's review threads (docs/01 §6): the open threads of its review block, which of them
// the panel shows, the one under the pointer, and the answers to them. Every answer is a
// write of its own through app-core, from the note as saved, after which the page shows
// what app-core wrote; the editor's marks (`reviewHighlight`) carry each thread's id.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/page.dart';
import '../rust/api/review.dart';
import 'editor_backend.dart';
import 'markdown_codec.dart';
import 'model/inline.dart';

// Runs a write from the note's rev, edits saved first, and shows the page it returns.
typedef PageWrite = Future<void> Function(Future<PageDoc> Function(String rev) write);

// The panel: closed, every thread, or a new one on `passage` being written.
sealed class ThreadsView {
  const ThreadsView();
}

class ThreadsClosed extends ThreadsView {
  const ThreadsClosed();
}

class ThreadsOpen extends ThreadsView {
  const ThreadsOpen({this.focus});

  // The thread to show first, as its mark was clicked.
  final String? focus;

  @override
  bool operator ==(Object other) => other is ThreadsOpen && other.focus == focus;

  @override
  int get hashCode => focus.hashCode;
}

class ThreadDraft extends ThreadsView {
  const ThreadDraft(this.passage);

  final String passage;

  @override
  bool operator ==(Object other) => other is ThreadDraft && other.passage == passage;

  @override
  int get hashCode => passage.hashCode;
}

// The writers app-core records for an agent and for the unnamed person at this device.
const _agentWriter = 'Agent';
const _ownWriter = 'User';

extension CommentHand on ThreadComment {
  bool get byAgent => writer == _agentWriter;
}

extension ThreadHand on ReviewThread {
  // Whose thread it is: only an agent proposes a change, else whoever wrote first.
  bool get byAgent => change != null || (comments.firstOrNull?.byAgent ?? false);
}

// A suggestion as the line holding its passage draws it.
@immutable
class LineSuggestion {
  const LineSuggestion({required this.id, required this.old, required this.words});

  final String id;
  final Inline old;
  // The new words; empty when the passage only goes.
  final Inline words;

  @override
  bool operator ==(Object other) =>
      other is LineSuggestion && other.id == id && other.old == old && other.words == words;

  @override
  int get hashCode => Object.hash(id, old, words);
}

class PageReview {
  PageReview({
    required this.backend,
    required this.path,
    required this.rights,
    required this._review,
    required this._write,
    this.shared = false,
  }) : threads = ValueNotifier(backend.reviewThreads(_review.value)) {
    _review.addListener(_reviewed);
    // Only where people comment through the server do comments carry their user name.
    if (rights.startsThreads) _whoAmI();
  }

  final EditorBackend backend;
  final String path;
  final PageRights rights;
  // Others reach the page, so its agent may be theirs: the review names no owner.
  final bool shared;
  final ValueListenable<String> _review;
  final PageWrite _write;
  final ValueNotifier<List<ReviewThread>> threads;
  final view = ValueNotifier<ThreadsView>(const ThreadsClosed());
  // The thread whose mark the pointer is over.
  final hovered = ValueNotifier<String?>(null);
  // An answer is being written; the panel's buttons wait.
  final busy = ValueNotifier(false);
  // What the last answer did, or why it failed, in words.
  final note = ValueNotifier<({String words, bool problem})?>(null);
  // The signed-in user's name, whose comments can be deleted; null until known or unpaired.
  final me = ValueNotifier<String?>(null);
  var _disposed = false;
  // The suggestions' Markdown as read once, so typing reads none again.
  final _inlines = <String, Inline>{};
  // What is typed for the new thread, kept nowhere else.
  var typed = '';

  bool get open => view.value is! ThreadsClosed;

  String get agentName => shared ? 'An agent' : 'Your agent';

  String nameOf(ThreadComment comment) => switch (comment.writer) {
    _agentWriter => agentName,
    _ownWriter => 'You',
    final writer => writer,
  };

  void _reviewed() {
    _inlines.clear();
    threads.value = backend.reviewThreads(_review.value);
  }

  Inline _inlineOf(String markdown) => _inlines[markdown] ??= backend.inlineOf(markdown);

  Future<void> _whoAmI() async {
    try {
      final name = await backend.signedInUser();
      if (!_disposed) me.value = name;
    } on Object {
      // Unknown, so no comment offers Delete.
    }
  }

  ReviewThread? threadOf(String id) {
    for (final thread in threads.value) {
      if (thread.id == id) return thread;
    }
    return null;
  }

  // Whether thread `id` is an agent's.
  bool byAgent(String id) => threadOf(id)?.byAgent ?? false;

  // Whether thread `id` proposes a change (a suggestion) rather than only comments.
  bool suggests(String id) => threadOf(id)?.change != null;

  // The suggestions drawn on `line`, in order: those whose passage it holds once, whole and as
  // the agent quoted it. Only the panel shows the others.
  List<LineSuggestion> suggestionsIn(Inline line) {
    if (!threads.value.any((thread) => thread.change != null)) return const [];
    final found = <LineSuggestion>[];
    for (final (:id, :start, :end) in threadsIn(line)) {
      final change = threadOf(id)?.change;
      if (change == null || marksAny(line.slice(end), {id})) continue;
      final passage = line.slice(start, end);
      final quoted = passage.asCode == change.old;
      if (!quoted && passage.asCode != _inlineOf(change.old).asCode) continue;
      found.add(LineSuggestion(id: id, old: passage, words: _inlineOf(change.new_)));
    }
    return found;
  }

  // The threads of those suggestions.
  Set<String> suggestedIn(Inline line) => {for (final each in suggestionsIn(line)) each.id};

  void show({String? focus}) {
    note.value = null;
    view.value = ThreadsOpen(focus: focus);
  }

  void close() => view.value = const ThreadsClosed();

  // Starts writing a thread on `passage`, the selected text of one paragraph; null when
  // the selection isn't one.
  void draft(String? passage) {
    if (passage == null || passage.trim().isEmpty) {
      view.value = const ThreadsOpen();
      note.value = (
        words:
            'Select words within one paragraph, outside page links and code, to comment on them.',
        problem: true,
      );
      return;
    }
    note.value = null;
    view.value = ThreadDraft(passage);
  }

  Future<bool> start(String passage, String text) => _run((rev) async {
    final answer = await backend.startThread(path, passage, text);
    if (answer.queued) note.value = (words: _queued, problem: false);
    return answer.page;
  }, then: const ThreadsOpen());

  Future<bool> reply(String id, String text) =>
      _run((rev) => backend.replyThread(path, rev, id, text));

  Future<bool> resolve(String id) => _run((rev) => backend.resolveThread(path, rev, id));

  Future<bool> accept(String id) => _run((rev) => backend.acceptChange(path, rev, id));

  // Deletes the user's own comment `comment` (its id) of thread `id`; the last one takes the thread.
  Future<bool> deleteComment(String id, String comment) => _run((rev) async {
    final answer = await backend.deleteThreadComment(path, id, comment);
    note.value = (words: answer.queued ? _deleteQueued : 'Comment deleted.', problem: false);
    return answer.page;
  });

  static const _queued = 'Sent. It shows for everyone once the server has it.';
  static const _deleteQueued = 'Deleted here. It goes for everyone once the server has it.';

  Future<bool> _run(Future<PageDoc> Function(String rev) write, {ThreadsView? then}) async {
    if (busy.value) return false;
    busy.value = true;
    note.value = null;
    try {
      await _write(write);
      if (then != null) view.value = then;
      return true;
    } on StateError catch (error) {
      note.value = (words: error.message, problem: true);
    } on Object catch (error) {
      note.value = (words: failureWords(error), problem: true);
    } finally {
      busy.value = false;
    }
    return false;
  }

  void dispose() {
    _disposed = true;
    _review.removeListener(_reviewed);
    for (final notifier in [threads, view, hovered, busy, note, me]) {
      notifier.dispose();
    }
  }
}

// The thread whose mark covers the character at `offset`, if any.
String? threadAt(Inline inline, int offset) {
  var at = 0;
  for (final run in inline.runs) {
    final next = at + run.text.length;
    if (offset >= at && offset < next) return threadOf(run.marks);
    at = next;
  }
  return null;
}

// The thread a run's marks anchor, if any.
String? threadOf(List<Mark> marks) {
  for (final mark in marks) {
    if (mark.type == 'reviewHighlight') return mark.attrs?['commentId'] as String?;
  }
  return null;
}

// The threads whose marks `inline` holds, in order, each with its first passage's span.
List<({String id, int start, int end})> threadsIn(Inline inline) {
  final found = <({String id, int start, int end})>[];
  var at = 0;
  for (final run in inline.runs) {
    final id = threadOf(run.marks);
    final next = at + run.text.length;
    if (id != null) {
      final last = found.lastOrNull;
      if (last != null && last.id == id && last.end == at) {
        found.last = (id: id, start: last.start, end: next);
      } else if (!found.any((each) => each.id == id)) {
        found.add((id: id, start: at, end: next));
      }
    }
    at = next;
  }
  return found;
}

// Whether `inline` holds a mark of any thread in `ids`.
bool marksAny(Inline inline, Set<String> ids) =>
    inline.runs.any((run) => ids.contains(threadOf(run.marks)));
