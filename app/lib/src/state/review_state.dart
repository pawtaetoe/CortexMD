// A pull request's Files changed tab (Phase D): its diff, the line comments on it, those
// waiting for the review, and the boxes being written in. Comments to the review wait here until
// Finish review sends them in one go; "Add single comment" and replies go to GitHub at once.
// Words not sent are kept on this device (`ReviewKeeper`), so they outlive the tab and the app;
// nothing is sent on its own. Live calls are off while GitHub can't be reached, and say why.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/github_calls.dart';
import '../rust/api/app.dart';
import '../rust/api/github_code.dart';
import '../rust/api/github_pulls.dart';
import 'diff_rows.dart';
import 'review_keeper.dart';
import 'sync_watch.dart';

// Said beside a live button that is off for want of a connection.
const needsConnection = 'Needs a connection';

const _noSpan = LineSpan('', '', 0, 0);

// A comment, reply or summary being written, kept while its box is out of sight.
class CommentDraft {
  CommentDraft([this._onWords, String? id, this._words = '']) : id = id ?? newNoteId();

  // The note it is kept as.
  final String id;
  final void Function(CommentDraft draft)? _onWords;
  String _words;
  // Whether it is on its way to GitHub, and why it last didn't get there.
  final sending = ValueNotifier(false);
  final failure = ValueNotifier<String?>(null);

  String get words => _words;

  set words(String words) {
    if (words == _words) return;
    _words = words;
    _onWords?.call(this);
  }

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
  // The head the diff is read at, which comments are made on.
  String headSha;
  // How many views show it.
  var views = 0;

  // Null while it reads.
  final files = ValueNotifier<List<DiffFile>?>(null);
  final failure = ValueNotifier<String?>(null);
  final comments = ValueNotifier<List<LineComment>>(const []);
  final pending = ValueNotifier<List<PendingComment>>(const []);
  // Those whose lines the diff no longer has: shown, and never sent.
  final unplaced = ValueNotifier<List<PendingComment>>(const []);
  // The span a comment is being written for.
  final composer = ValueNotifier<LineSpan?>(null);
  // What is written for `composer`; a new one for each span.
  late var draft = CommentDraft(_keepTyping);
  // The open reply boxes, by the comment they answer.
  final replies = <int, CommentDraft>{};
  // The words that go with Finish review.
  late var summary = CommentDraft(_keepSummary);
  // The long files whose diff was asked for.
  final loaded = <String>{};
  // The span a drag over line numbers has covered so far.
  final selection = ValueNotifier<LineSpan?>(null);
  // Whether live calls are off: sync says offline, or the last live call couldn't reach GitHub.
  final offline = ValueNotifier(false);
  // The latter of the two, which asking GitHub again can end.
  final unreachable = ValueNotifier(false);

  late final keeper = ReviewKeeper(github, pull);
  // The notes that came back from the device and are still unsent, by id, with their kind.
  final returned = ValueNotifier<Map<String, String>>(const {});
  // Whether a send ended without GitHub's answer, so it may have gone through.
  final unsure = ValueNotifier(false);
  // Notes read from the device that have no place on screen yet.
  var _held = <ReviewNote>[];
  var _sendings = <String>[];
  Future<void>? _restoring;

  // What changes the rows among the lines; the line numbers' selection doesn't.
  late final Listenable notes = Listenable.merge([comments, pending, unplaced, composer]);

  DiffNotes get diffNotes => DiffNotes(
    comments: comments.value,
    pending: pending.value,
    unplaced: unplaced.value,
    composer: composer.value,
  );

  // Whether words wait here to be sent.
  bool get holdsWords =>
      pending.value.isNotEmpty ||
      unplaced.value.isNotEmpty ||
      draft.hasWords ||
      summary.hasWords ||
      replies.values.any((each) => each.hasWords);

  // A write still on its way may finish after this, so the notifiers are left to be collected.
  void dispose() {
    sync.removeListener(_reach);
    keeper.flush();
  }

  void _reach() => offline.value = unreachable.value || sync.value?.look == SyncLook.offline;

  void _reached(Object? error) {
    unreachable.value = error != null && isOffline(error);
    _reach();
  }

  // Reads the diff and the comments on it; again for Refresh and Try again.
  Future<void> load() async {
    final again = failure.value != null;
    failure.value = null;
    await (_restoring ??= _restore());
    try {
      // The head may have moved since the tab opened.
      if (again) headSha = (await github.pullLive(pull)).headSha;
      final read = await Future.wait([github.pullFiles(pull), github.lineComments(pull)]);
      files.value = read[0] as List<DiffFile>;
      comments.value = read[1] as List<LineComment>;
      _place();
      _reached(null);
    } on Object catch (error) {
      failure.value = failureWords(error);
      _reached(error);
    }
  }

  // Reads what was kept on this device; without it the review works as a new one.
  Future<void> _restore() async {
    try {
      _take(await keeper.read());
    } on Object catch (error) {
      keeper.failure.value = failureWords(error);
    }
  }

  void _take(List<ReviewNote> kept) {
    _held = [...kept.where((note) => note.kind != noteSending)];
    _sendings = [
      for (final note in kept)
        if (note.kind == noteSending) note.id,
    ];
    returned.value = {for (final note in _held) note.id: note.kind};
    // With nothing left to send again, how the send ended no longer matters.
    if (_held.isEmpty) {
      _sendings
        ..forEach(keeper.drop)
        ..clear();
    }
    unsure.value = _sendings.isNotEmpty;
  }

  // The GitHub token changed: another account's words, or none, take the place of these.
  Future<void> accountChanged() async {
    final before = keeper.account;
    final List<ReviewNote> kept;
    try {
      kept = await keeper.read();
    } on Object {
      return;
    }
    if (keeper.account == before) return;
    _clear();
    _take(kept);
    if (files.value != null) _place();
  }

  void _clear() {
    pending.value = const [];
    unplaced.value = const [];
    replies.clear();
    _held = [];
    returned.value = const {};
    unsure.value = false;
    draft = CommentDraft(_keepTyping);
    summary = CommentDraft(_keepSummary);
    composer.value = null;
    // Open reply boxes close.
    comments.value = [...comments.value];
  }

  // Sets each note where it belongs in the diff now shown. A comment stays on its line only
  // while that line still reads as it did.
  void _place({LineSpan? closed}) {
    final now = files.value;
    if (now == null) return;
    bool stands(PendingComment each) => codeAt(now, each.span) == each.code;
    final all = [...pending.value];
    final lost = [...unplaced.value];
    final roots = {for (final comment in comments.value) comment.id};

    if (composer.value case final span? when codeAt(now, span) != _composerCode) {
      if (draft.hasWords) lost.add(PendingComment(draft.id, span, draft.words, _composerCode));
      draft = CommentDraft(_keepTyping);
      composer.value = null;
    }
    final later = <ReviewNote>[];
    for (final note in _held) {
      final span = LineSpan(note.path, note.side, note.fromLine, note.toLine);
      final comment = PendingComment(note.id, span, note.body, note.code);
      switch (note.kind) {
        case notePending:
          all.add(comment);
        case noteTyping when !stands(comment):
          lost.add(comment);
        case noteTyping when composer.value == null && !draft.hasWords && span != closed:
          draft = CommentDraft(_keepTyping, note.id, note.body);
          _composerCode = note.code;
          composer.value = span;
        case noteReply when !roots.contains(note.replyTo):
          lost.add(comment);
        case noteReply when !replies.containsKey(note.replyTo):
          replies[note.replyTo!] = _replyDraft(note.replyTo!, note.id, note.body);
        case noteSummary when !summary.hasWords:
          summary = CommentDraft(_keepSummary, note.id, note.body);
        // Another window's box for the same place; it opens once this one is done.
        default:
          later.add(note);
      }
    }
    _held = later;
    unplaced.value = [...lost, ...all.where((each) => !stands(each))];
    pending.value = [...all.where(stands)];
  }

  // Asks GitHub again after a call couldn't reach it, by reading the comments anew. The diff
  // stays, as the words written belong to its lines. Any answer, a refusal too, turns the live
  // calls back on.
  Future<void> check() => _write(() async => comments.value = await github.lineComments(pull));

  // The lines `composer` covers, as they read when it opened.
  var _composerCode = '';

  void _keep(String id, String kind, LineSpan span, String body, {String code = '', int? to}) =>
      body.trim().isEmpty
      ? _drop(id)
      : keeper.put(
          ReviewNote(
            id: id,
            kind: kind,
            path: span.path,
            side: span.side,
            fromLine: span.from,
            toLine: span.to,
            code: code,
            replyTo: to,
            body: body,
          ),
        );

  void _drop(String id) {
    keeper.drop(id);
    returned.value = {...returned.value}..remove(id);
  }

  void _keepTyping(CommentDraft each) =>
      _keep(each.id, noteTyping, composer.value ?? _noSpan, each.words, code: _composerCode);

  void _keepSummary(CommentDraft each) => _keep(each.id, noteSummary, _noSpan, each.words);

  CommentDraft _replyDraft(int to, [String? id, String words = '']) => CommentDraft(
    (each) {
      final root = comments.value.where((comment) => comment.id == to).firstOrNull;
      final line = root?.line ?? 0;
      final span = root == null ? _noSpan : LineSpan(root.path, root.side, line, line);
      _keep(each.id, noteReply, span, each.words, to: to);
    },
    id,
    words,
  );

  void beginReply(int to) => replies[to] = _replyDraft(to);

  void cancelReply(int to) {
    if (replies.remove(to) case final closed?) _drop(closed.id);
  }

  void begin(LineSpan span) {
    selection.value = null;
    if (span != composer.value) {
      _drop(draft.id);
      draft = CommentDraft(_keepTyping);
      _composerCode = codeAt(files.value ?? const [], span) ?? '';
    }
    composer.value = span;
  }

  void cancelComposer() {
    _drop(draft.id);
    _closeComposer();
  }

  void _closeComposer() {
    final closed = composer.value;
    draft = CommentDraft(_keepTyping);
    composer.value = null;
    _place(closed: closed);
  }

  // The open box's words wait for the review, kept as the same note.
  void addToReview() {
    final span = composer.value;
    if (span == null || !draft.hasWords) return;
    final added = PendingComment(draft.id, span, draft.words.trim(), _composerCode);
    pending.value = [...pending.value, added];
    _keep(added.id, notePending, span, added.body, code: added.code);
    _closeComposer();
  }

  void removePending(String id) {
    _drop(id);
    pending.value = [...pending.value.where((each) => each.id != id)];
    unplaced.value = [...unplaced.value.where((each) => each.id != id)];
  }

  // Deletes every word here that isn't sent.
  void discardAll() {
    final ids = [
      for (final each in [...pending.value, ...unplaced.value]) each.id,
      for (final each in [draft, summary, ...replies.values]) each.id,
      for (final note in _held) note.id,
      ..._sendings,
    ];
    ids.forEach(keeper.drop);
    _sendings = [];
    _clear();
    keeper.flush();
  }

  // Whether everything typed here is on the device now.
  Future<bool> keep() => keeper.flush();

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

  // Sends to GitHub, with a note of it on the device until GitHub answers. `accepted` runs as
  // soon as it has, and what it drops is gone from the device before anything else is asked.
  Future<String?> _send<T>(Future<T> Function() send, void Function(T made) accepted) async {
    final id = newNoteId();
    _sendings.add(id);
    _keep(id, noteSending, _noSpan, noteSending);
    await keeper.flush();
    return _write(() async {
      final T made;
      try {
        made = await send();
      } on Object catch (error) {
        if (_mayHaveArrived(error)) {
          unsure.value = true;
        } else {
          _sendings.remove(id);
          keeper.drop(id);
          await keeper.flush();
        }
        rethrow;
      }
      accepted(made);
      _sendings
        ..forEach(keeper.drop)
        ..clear();
      unsure.value = false;
      await keeper.flush();
    });
  }

  // Whether GitHub may have taken what ended in `error`: it gave no answer, or an odd one.
  static bool _mayHaveArrived(Object error) =>
      error is! BridgeError || isOffline(error) || error.code == 'INTERNAL';

  // Posts a draft now; its words stay, with the reason, when GitHub doesn't take them.
  Future<void> _post(
    CommentDraft draft,
    Future<LineComment> Function(String body) post,
    VoidCallback close,
  ) async {
    if (!draft.hasWords || draft.sending.value) return;
    draft.failure.value = null;
    draft.sending.value = true;
    draft.failure.value = await _send(() => post(draft.words.trim()), (made) {
      _drop(draft.id);
      close();
      comments.value = [...comments.value, made];
    });
    draft.sending.value = false;
  }

  // "Add single comment": the open box's words, posted now.
  Future<void> addSingle() async {
    final (span, sent) = (composer.value, draft);
    if (span == null) return;
    await _post(sent, (body) => github.lineComment(pull, headSha, span.commentOf(body)), () {
      if (draft == sent) _closeComposer();
    });
  }

  // Posts the open reply to the comment `to`.
  Future<void> reply(int to) async {
    final sent = replies[to];
    if (sent == null) return;
    await _post(sent, (body) => github.replyLineComment(pull, to, body), () {
      if (replies[to] == sent) replies.remove(to);
    });
  }

  // Finish review: one review with the summary and every pending comment. `event` is COMMENT,
  // APPROVE or REQUEST_CHANGES.
  Future<String?> finish(String event) async {
    final (sent, words, body) = (pending.value, summary, summary.words);
    final failed = await _send(
      () => github.reviewPull(pull, headSha, event, body.trim(), [
        for (final each in sent) each.span.commentOf(each.body),
      ]),
      (_) {
        for (final each in sent) {
          _drop(each.id);
        }
        pending.value = [...pending.value.where((each) => !sent.contains(each))];
        if (words.words == body) {
          _drop(words.id);
          summary = CommentDraft(_keepSummary);
        }
        _place();
      },
    );
    if (failed == null) await check();
    return failed;
  }
}
