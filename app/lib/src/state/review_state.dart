// A pull request's Files changed tab (Phase D): its diff, the line comments on it, those
// waiting for the review, and the box being written in. Comments to the review wait here until
// Finish review sends them in one go; "Add single comment" and replies go to GitHub at once.
// Live calls are off while GitHub can't be reached, and say why.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/github_calls.dart';
import '../rust/api/app.dart' show BridgeError;
import '../rust/api/github_code.dart';
import '../rust/api/github_pulls.dart';
import 'diff_rows.dart';
import 'sync_watch.dart';

// Said beside a live button that is off for want of a connection.
const needsConnection = 'Needs a connection';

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
  // The span a drag over line numbers has covered so far.
  final selection = ValueNotifier<LineSpan?>(null);
  // Whether live calls are off: sync says offline, or the last live call couldn't reach GitHub.
  final offline = ValueNotifier(false);
  var _unreachable = false;
  var _pendingIds = 0;

  // What changes the rows among the lines; the line numbers' selection doesn't.
  late final Listenable notes = Listenable.merge([comments, pending, composer]);

  DiffNotes get diffNotes =>
      DiffNotes(comments: comments.value, pending: pending.value, composer: composer.value);

  // A write still on its way may finish after this, so the notifiers are left to be collected.
  void dispose() => sync.removeListener(_reach);

  void _reach() => offline.value = _unreachable || sync.value?.look == SyncLook.offline;

  void _reached(Object? error) {
    _unreachable = error is BridgeError && error.code == 'SERVER_OFFLINE';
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

  void begin(LineSpan span) {
    selection.value = null;
    composer.value = span;
  }

  void cancelComposer() => composer.value = null;

  // The open box's words wait for the review.
  void addToReview(String body) {
    final span = composer.value;
    if (span == null || body.trim().isEmpty) return;
    pending.value = [...pending.value, PendingComment(++_pendingIds, span, body.trim())];
    composer.value = null;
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

  // "Add single comment": the open box's words, posted now.
  Future<String?> addSingle(String body) {
    final span = composer.value;
    if (span == null || body.trim().isEmpty) return Future.value(null);
    return _write(() async {
      final made = await github.lineComment(pull, headSha, span.commentOf(body.trim()));
      comments.value = [...comments.value, made];
      if (composer.value == span) composer.value = null;
    });
  }

  Future<String?> reply(int to, String body) {
    if (body.trim().isEmpty) return Future.value(null);
    return _write(() async {
      final made = await github.replyLineComment(pull, to, body.trim());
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
