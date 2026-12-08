// A page's review threads (docs/01 §6): the open threads of its review block, which of them
// the panel shows, the one under the pointer, and the answers to them. Every answer is a
// write of its own through app-core, from the note as saved, after which the page shows
// what app-core wrote; the editor's marks (`reviewHighlight`) carry each thread's id.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/page.dart';
import '../rust/api/review.dart';
import 'editor_backend.dart';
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

class PageReview {
  PageReview({
    required this.backend,
    required this.path,
    required this.rights,
    required this._review,
    required this._write,
  }) : threads = ValueNotifier(backend.reviewThreads(_review.value)) {
    _review.addListener(_read);
  }

  final EditorBackend backend;
  final String path;
  final PageRights rights;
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

  bool get open => view.value is! ThreadsClosed;

  void _read() => threads.value = backend.reviewThreads(_review.value);

  ReviewThread? threadOf(String id) {
    for (final thread in threads.value) {
      if (thread.id == id) return thread;
    }
    return null;
  }

  // Whether thread `id` proposes a change (a suggestion) rather than only comments.
  bool suggests(String id) => threadOf(id)?.change != null;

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
        words: 'Select a passage within one paragraph to comment on it.',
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

  static const _queued = 'Sent. It shows for everyone once the server has it.';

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
    _review.removeListener(_read);
    for (final notifier in [threads, view, hovered, busy, note]) {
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

// Whether `inline` holds a mark of any thread in `ids`.
bool marksAny(Inline inline, Set<String> ids) =>
    inline.runs.any((run) => ids.contains(threadOf(run.marks)));
