// A pull request's Files changed tab (Phase D): its diff, the line comments on it, those
// waiting for the review, and the boxes being written in. Comments to the review wait here until
// Finish review sends them in one go; "Add single comment" and replies go to GitHub at once.
// The workspace keeps it while it holds words not sent, so they outlive the tab. Live calls are
// off while GitHub can't be reached, and say why.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/github_calls.dart';
import '../rust/api/github_code.dart';
import '../rust/api/github_pulls.dart';
import 'diff_rows.dart';
import 'sync_watch.dart';

// Said beside a live button that is off for want of a connection.
const needsConnection = 'Needs a connection';

// A comment or reply being written, kept while its box is out of sight.
class CommentDraft {
  var words = '';
  // Whether it is on its way to GitHub, and why it last didn't get there.
  final sending = ValueNotifier(false);
  final failure = ValueNotifier<String?>(null);

  bool get hasWords => words.trim().isNotEmpty;
}

class ReviewState {
  ReviewState({
    required this.github,
    required this.pull,
    required this.headSha,
    required this.sync,
  }) {
    sync.addListener(_reach);
  }

  final GitHubCalls github;
  // Sync's reach: offline there is offline here.
  final ValueListenable<SyncView?> sync;
  final String pull;
  // The head the diff is read at, which a single comment is made on.
  final String headSha;

  // Null while it reads.
  final files = ValueNotifier<List<DiffFile>?>(null);
  final failure = ValueNotifier<String?>(null);
  final comments = ValueNotifier<List<LineComment>>(const []);
  final pending = ValueNotifier<List<PendingComment>>(const []);
  // The span a comment is being written for.
  final composer = ValueNotifier<LineSpan?>(null);
  // What is written for `composer`; a new one for each span.
  var draft = CommentDraft();
  // The open reply boxes, by the comment they answer.
  final replies = <int, CommentDraft>{};
  // The long files whose diff was asked for.
  final loaded = <String>{};
  // The span a drag over line numbers has covered so far.
  final selection = ValueNotifier<LineSpan?>(null);
  // Whether live calls are off: sync says offline, or the last live call couldn't reach GitHub.
  final offline = ValueNotifier(false);
  // The latter of the two, which asking GitHub again can end.
  final unreachable = ValueNotifier(false);
  var _pendingIds = 0;

  // What changes the rows among the lines; the line numbers' selection doesn't.
  late final Listenable notes = Listenable.merge([comments, pending, composer]);

  DiffNotes get diffNotes =>
      DiffNotes(comments: comments.value, pending: pending.value, composer: composer.value);

  // Whether leaving now would lose words.
  bool get holdsWords =>
      pending.value.isNotEmpty || draft.hasWords || replies.values.any((each) => each.hasWords);

  // A write still on its way may finish after this, so the notifiers are left to be collected.
  void dispose() => sync.removeListener(_reach);

  void _reach() => offline.value = unreachable.value || sync.value?.look == SyncLook.offline;

  void _reached(Object? error) {
    unreachable.value = error != null && isOffline(error);
    _reach();
  }

  // Reads the diff and the comments on it; again for Refresh and Try again.
  Future<void> load() async {
    failure.value = null;
    try {
      final read = await Future.wait([github.pullFiles(pull), github.lineComments(pull)]);
      files.value = read[0] as List<DiffFile>;
      comments.value = read[1] as List<LineComment>;
      _reached(null);
    } on Object catch (error) {
      failure.value = failureWords(error);
      _reached(error);
    }
  }

  // Asks GitHub again after a call couldn't reach it, by reading the comments anew. The diff
  // stays, as the words written belong to its lines. Any answer, a refusal too, turns the live
  // calls back on.
  Future<void> check() => _write(() async => comments.value = await github.lineComments(pull));

  void begin(LineSpan span) {
    selection.value = null;
    if (span != composer.value) draft = CommentDraft();
    composer.value = span;
  }

  void cancelComposer() {
    draft = CommentDraft();
    composer.value = null;
  }

  // The open box's words wait for the review.
  void addToReview() {
    final span = composer.value;
    if (span == null || !draft.hasWords) return;
    pending.value = [...pending.value, PendingComment(++_pendingIds, span, draft.words.trim())];
    cancelComposer();
  }

  void removePending(int id) => pending.value = [
    for (final each in pending.value)
      if (each.id != id) each,
  ];

  // Runs a live write; the failure in words, or null once it worked.
  Future<String?> _write(Future<void> Function() run) async {
    try {
      await run();
      _reached(null);
      return null;
    } on Object catch (error) {
      _reached(error);
      return failureWords(error);
    }
  }

  // Posts a draft now; its words stay, with the reason, when GitHub doesn't take them.
  Future<void> _post(CommentDraft draft, Future<void> Function(String body) post) async {
    if (!draft.hasWords || draft.sending.value) return;
    draft.failure.value = null;
    draft.sending.value = true;
    draft.failure.value = await _write(() => post(draft.words.trim()));
    draft.sending.value = false;
  }

  // "Add single comment": the open box's words, posted now.
  Future<void> addSingle() async {
    final (span, sent) = (composer.value, draft);
    if (span == null) return;
    await _post(sent, (body) async {
      final made = await github.lineComment(pull, headSha, span.commentOf(body));
      comments.value = [...comments.value, made];
      if (draft == sent) cancelComposer();
    });
  }

  // Posts the open reply to the comment `to`.
  Future<void> reply(int to) async {
    final sent = replies[to];
    if (sent == null) return;
    await _post(sent, (body) async {
      final made = await github.replyLineComment(pull, to, body);
      if (replies[to] == sent) replies.remove(to);
      comments.value = [...comments.value, made];
    });
  }

  // Finish review: one review with every pending comment. `event` is COMMENT, APPROVE or
  // REQUEST_CHANGES.
  Future<String?> finish(String event, String body) => _write(() async {
    final sent = pending.value;
    final after = await github.reviewPull(pull, event, body.trim(), [
      for (final each in sent) each.span.commentOf(each.body),
    ]);
    comments.value = after;
    pending.value = [
      for (final each in pending.value)
        if (!sent.contains(each)) each,
    ];
  });
}
