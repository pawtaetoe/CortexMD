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

// How often a diff is read while pushes keep coming in between.
const _headTries = 3;

// A comment, reply or summary being written, kept while its box is out of sight.
class CommentDraft {
  CommentDraft([this._onWords, String? id, this._words = '', this.span = _noSpan])
    : id = id ?? newNoteId();

  // The note it is kept as.
  final String id;
  // For a reply, the line its thread is on.
  final LineSpan span;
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

// What a push after the diff was read means for it.
enum NewCommits {
  none,
  // The diff on screen is the one before the push, left to who is writing on it.
  waiting,
  // The diff on screen took the place of an older one.
  shown,
}

// The review itself, among what a `noteSending` note says was on its way; else a draft's id.
const _wholeReview = 'review';

const _leftScreen = 'Nothing was sent, as the words were discarded or the GitHub account changed.';
const _notNoted =
    'Nothing was sent, as this device couldn’t save that it is on its way. Your words are still '
    'here.';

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
  // The head the diff on screen was read at, which everything sent names.
  String headSha;
  // The head the page gave last.
  late String _pageHead = headSha;
  final newCommits = ValueNotifier(NewCommits.none);
  // How many views show it.
  var views = 0;
  // Whether Finish review is open, so the diff under it stays.
  var finishOpen = false;
  // Whether the review is on its way to GitHub.
  final finishing = ValueNotifier(false);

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
  // The sends GitHub hasn't answered, by their note's id, with what was sent.
  final _sendings = <String, String>{};
  // Those of them that ended.
  final _unanswered = <String>{};
  Future<void>? _restoring;
  Future<String?>? _loading;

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

  // Whether it must outlive its views.
  bool get inUse => holdsWords || finishing.value;

  // Whether the diff has to stay as it is: someone is writing on it or about to send.
  bool get _writing =>
      finishOpen ||
      finishing.value ||
      views > 1 ||
      draft.hasWords ||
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

  // The page read the pull request's head as `sha`: a newer diff takes this one's place at once,
  // or when asked for while someone is writing.
  Future<void> headIs(String sha) async {
    final news = sha != _pageHead;
    _pageHead = sha;
    await _loading;
    if (files.value == null) {
      await load();
    } else if (sha == headSha) {
      if (newCommits.value == NewCommits.waiting) newCommits.value = NewCommits.none;
    } else if (!news) {
      // The page was read before the diff, which is the newer one.
      return;
    } else if (_writing) {
      newCommits.value = NewCommits.waiting;
    } else {
      await load(asked: false);
    }
  }

  // Reads the diff and the comments on it, and again for a newer one; the failure in words, or
  // null. It leaves the diff under an open Finish review, and, unless `asked` for, to who began
  // writing meanwhile.
  Future<String?> load({bool asked = true}) =>
      _loading ??= _load(asked).whenComplete(() => _loading = null);

  Future<String?> _load(bool asked) async {
    failure.value = null;
    await (_restoring ??= _restore());
    final shown = files.value != null;
    try {
      final (sha, changed, made) = await _readDiff();
      if (shown && (finishOpen || !asked && _writing)) {
        newCommits.value = NewCommits.waiting;
        return null;
      }
      if (shown) newCommits.value = sha == headSha ? NewCommits.none : NewCommits.shown;
      headSha = sha;
      files.value = changed;
      comments.value = made;
      _place();
      _reached(null);
      return null;
    } on Object catch (error) {
      final words = failureWords(error);
      // The diff on screen stays, with the way to the newer one.
      if (shown) {
        newCommits.value = NewCommits.waiting;
      } else {
        failure.value = words;
      }
      _reached(error);
      return words;
    }
  }

  // The diff with its head, read again when a push came in between, as GitHub answers with the
  // newest diff whichever head was read before.
  Future<(String, List<DiffFile>, List<LineComment>)> _readDiff() async {
    var head = headSha;
    for (var tries = 0; tries < _headTries; tries++) {
      final read = await Future.wait([github.pullFiles(pull), github.lineComments(pull)]);
      final now = (await github.pullLive(pull)).headSha;
      if (now == head) return (head, read[0] as List<DiffFile>, read[1] as List<LineComment>);
      head = now;
    }
    throw const BridgeError(
      code: 'CONFLICT',
      message: 'New commits keep coming in. Try again in a moment.',
    );
  }

  // Reads what was kept on this device; without it the review works as a new one, and the next
  // load reads again.
  Future<void> _restore() async {
    // Words typed since a read that failed are kept first, as reading drops what waits.
    if (!await keeper.flush()) {
      _restoring = null;
      return;
    }
    final known = keeper.signIn != null;
    try {
      final now = await keeper.read();
      // Another account's by now.
      if (known && !now.same) _clear();
      _take(now.notes);
    } on Object catch (error) {
      keeper.failure.value = failureWords(error);
      _restoring = null;
    }
  }

  void _take(List<ReviewNote> kept) {
    final back = [...kept.where((note) => note.kind != noteSending)];
    _held = [..._held, ...back];
    returned.value = {...returned.value, for (final note in back) note.id: note.kind};
    for (final note in kept.where((note) => note.kind == noteSending)) {
      _sendings[note.id] = note.body;
      _unanswered.add(note.id);
    }
    // With nothing left to send again, how the send ended no longer matters.
    if (_held.isEmpty && !holdsWords) _settle((_) => true);
    unsure.value = _unanswered.isNotEmpty;
  }

  // The sends of what `settled` names no longer matter.
  void _settle(bool Function(String what) settled) {
    final ids = [
      for (final MapEntry(key: id, value: what) in _sendings.entries)
        if (settled(what)) id,
    ];
    for (final id in ids) {
      _sendings.remove(id);
      _unanswered.remove(id);
      keeper.drop(id);
    }
    unsure.value = _unanswered.isNotEmpty;
  }

  // The GitHub token changed: another account's words, or none, take the place of these. Words
  // written before GitHub said whose this token is stay, and are kept under its account. The
  // account whose words left the screen, if any did, with whether the device has them all.
  Future<({String? account, bool kept})?> accountChanged({bool removed = false}) async {
    final before = keeper.account;
    // While it is known, what waits still goes under it where the device takes it.
    if (before != null) await keeper.flush();
    var gone = removed;
    var lost = removed && keeper.forget();
    var notes = const <ReviewNote>[];
    try {
      final now = await keeper.read();
      notes = now.notes;
      gone |= !now.same;
      lost |= now.lost;
    } on Object {
      // Whose words these are now can't be told, so they aren't left to be sent.
      gone = true;
      lost |= keeper.forget();
      _restoring = null;
    }
    if (!gone && keeper.account == before) return null;
    final left = gone && holdsWords ? (account: before, kept: !lost) : null;
    if (gone) _clear();
    _take(notes);
    if (files.value != null) _place();
    if (!gone) await keeper.flush();
    return left;
  }

  void _clear() {
    _sendings.clear();
    _unanswered.clear();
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
  // while that line and those next to it still read as they did.
  void _place({LineSpan? closed}) {
    final now = files.value;
    if (now == null) return;
    bool stands(PendingComment each) => aroundAt(now, each.span) == each.around;
    final all = [...pending.value];
    final lost = [...unplaced.value];
    final roots = {for (final comment in comments.value) comment.id};

    if (composer.value case final span? when aroundAt(now, span) != _composerAround) {
      if (draft.hasWords) {
        lost.add(PendingComment(draft.id, span, draft.words, _composerCode, _composerAround));
      }
      draft = CommentDraft(_keepTyping);
      composer.value = null;
    }
    // The comment a reply answers was deleted.
    for (final to in [...replies.keys.where((to) => !roots.contains(to))]) {
      final open = replies.remove(to)!;
      if (open.hasWords) lost.add(PendingComment(open.id, open.span, open.words));
    }
    final later = <ReviewNote>[];
    for (final note in _held) {
      final span = LineSpan(note.path, note.side, note.fromLine, note.toLine);
      final comment = PendingComment(note.id, span, note.body, note.code, note.around);
      switch (note.kind) {
        case notePending:
          all.add(comment);
        case noteTyping when !stands(comment):
          lost.add(comment);
        case noteTyping when composer.value == null && !draft.hasWords && span != closed:
          draft = CommentDraft(_keepTyping, note.id, note.body);
          _composerCode = note.code;
          _composerAround = note.around;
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

  // The lines `composer` covers, and those with the ones next to them, as they read when it
  // opened.
  var _composerCode = '';
  var _composerAround = '';

  void _keep(
    String id,
    String kind,
    LineSpan span,
    String body, {
    String code = '',
    String around = '',
    int? to,
  }) => body.trim().isEmpty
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
            around: around,
            replyTo: to,
            body: body,
          ),
        );

  // Sent or discarded: so are the sends of it that weren't answered.
  void _drop(String id) {
    keeper.drop(id);
    returned.value = {...returned.value}..remove(id);
    _settle((what) => what == id);
  }

  void _keepTyping(CommentDraft each) => _keep(
    each.id,
    noteTyping,
    composer.value ?? _noSpan,
    each.words,
    code: _composerCode,
    around: _composerAround,
  );

  void _keepSummary(CommentDraft each) {
    _keep(each.id, noteSummary, _noSpan, each.words);
    _settleEmptyReview();
  }

  // With nothing left of a review, how sending it ended no longer matters.
  void _settleEmptyReview() {
    if (pending.value.isEmpty && unplaced.value.isEmpty && !summary.hasWords && !finishing.value) {
      _settle((what) => what == _wholeReview);
    }
  }

  CommentDraft _replyDraft(int to, [String? id, String words = '']) {
    final root = comments.value.where((comment) => comment.id == to).firstOrNull;
    final line = root?.line ?? 0;
    return CommentDraft(
      (each) => _keep(each.id, noteReply, each.span, each.words, to: to),
      id,
      words,
      root == null ? _noSpan : LineSpan(root.path, root.side, line, line),
    );
  }

  void beginReply(int to) => replies[to] = _replyDraft(to);

  void cancelReply(int to) {
    if (replies.remove(to) case final closed?) _drop(closed.id);
  }

  void begin(LineSpan span) {
    selection.value = null;
    if (span != composer.value) {
      _drop(draft.id);
      draft = CommentDraft(_keepTyping);
      final shown = files.value ?? const <DiffFile>[];
      _composerCode = codeAt(shown, span) ?? '';
      _composerAround = aroundAt(shown, span) ?? '';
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
    // On its way already, it would go out a second time with the review.
    if (span == null || !draft.hasWords || draft.sending.value) return;
    final added = PendingComment(
      draft.id,
      span,
      draft.words.trim(),
      _composerCode,
      _composerAround,
    );
    pending.value = [...pending.value, added];
    _keep(added.id, notePending, span, added.body, code: added.code, around: added.around);
    _closeComposer();
  }

  // Not while the review is on its way, as it would still arrive.
  void removePending(String id) {
    if (finishing.value) return;
    _takeOff(id);
    _settleEmptyReview();
  }

  // Takes a comment off the screen and the device.
  void _takeOff(String id) {
    _drop(id);
    pending.value = [...pending.value.where((each) => each.id != id)];
    unplaced.value = [...unplaced.value.where((each) => each.id != id)];
  }

  // Deletes every word here that isn't sent; none while the review is on its way.
  void discardAll() {
    if (finishing.value) return;
    final ids = [
      for (final each in [...pending.value, ...unplaced.value]) each.id,
      for (final each in [draft, summary, ...replies.values]) each.id,
      for (final note in _held) note.id,
      ..._sendings.keys,
    ];
    ids.forEach(keeper.drop);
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

  // Sends `what` to GitHub, with a note of it on the device until GitHub answers. `accepted` runs
  // as soon as it has, and what it drops is gone from the device before anything else is asked.
  // Rust refuses it once another token than the one it was written under is in use.
  Future<String?> _send<T>(
    String what,
    Future<T> Function(int signIn) send,
    void Function(T made) accepted,
  ) async {
    final (id, before) = (newNoteId(), keeper.signIn);
    _sendings[id] = what;
    _keep(id, noteSending, _noSpan, what);
    await keeper.flush();
    if (!_sendings.containsKey(id)) return _leftScreen;
    // Learned by that write, when reading it failed before.
    final signIn = before ?? keeper.signIn;
    // Without the note, a crash would leave nothing to say that it may have arrived.
    if (signIn == null || keeper.lacks(id)) {
      final why = keeper.failure.value ?? '';
      _sendings.remove(id);
      keeper.drop(id);
      await keeper.flush();
      return '$_notNoted $why'.trimRight();
    }
    return _write(() async {
      final T made;
      try {
        made = await send(signIn);
      } on Object catch (error) {
        // Gone when it was discarded, or the account changed, meanwhile.
        if (!_sendings.containsKey(id)) rethrow;
        if (_mayHaveArrived(error)) {
          _unanswered.add(id);
          unsure.value = true;
        } else {
          _sendings.remove(id);
          keeper.drop(id);
          await keeper.flush();
        }
        rethrow;
      }
      accepted(made);
      _settle((each) => each == what);
      await keeper.flush();
    });
  }

  // Whether GitHub may have taken what ended in `error`: it gave no answer, or an odd one.
  static bool _mayHaveArrived(Object error) =>
      error is! BridgeError || isOffline(error) || error.code == 'INTERNAL';

  // Posts a draft now; its words stay, with the reason, when GitHub doesn't take them.
  Future<void> _post(
    CommentDraft draft,
    Future<LineComment> Function(int signIn, String body) post,
    VoidCallback close,
  ) async {
    if (!draft.hasWords || draft.sending.value) return;
    draft.failure.value = null;
    draft.sending.value = true;
    final body = draft.words.trim();
    draft.failure.value = await _send(draft.id, (signIn) => post(signIn, body), (made) {
      close();
      // Set apart by a newer diff meanwhile.
      _takeOff(draft.id);
      comments.value = [...comments.value, made];
    });
    draft.sending.value = false;
  }

  // "Add single comment": the open box's words, posted now.
  Future<void> addSingle() async {
    final (span, sent, sha) = (composer.value, draft, headSha);
    if (span == null) return;
    await _post(sent, (by, body) => github.lineComment(by, pull, sha, span.commentOf(body)), () {
      if (draft == sent) _closeComposer();
    });
  }

  // Posts the open reply to the comment `to`.
  Future<void> reply(int to) async {
    final sent = replies[to];
    if (sent == null) return;
    await _post(sent, (by, body) => github.replyLineComment(by, pull, to, body), () {
      if (replies[to] == sent) replies.remove(to);
    });
  }

  // Finish review: one review with the summary and every pending comment. `event` is COMMENT,
  // APPROVE or REQUEST_CHANGES. While one is on its way no other goes out.
  Future<String?> finish(String event) async {
    if (finishing.value) return 'Your review is still being sent.';
    if (files.value == null) return 'Wait until the changes are shown.';
    finishing.value = true;
    final (sent, words, body, sha) = (pending.value, summary, summary.words, headSha);
    try {
      final failed = await _send(
        _wholeReview,
        (signIn) => github.reviewPull(signIn, pull, sha, event, body.trim(), [
          for (final each in sent) each.span.commentOf(each.body),
        ]),
        (_) {
          for (final each in sent) {
            _takeOff(each.id);
          }
          if (summary == words && words.words == body) {
            _drop(words.id);
            summary = CommentDraft(_keepSummary);
          }
          if (newCommits.value == NewCommits.shown) newCommits.value = NewCommits.none;
          _place();
        },
      );
      if (failed == null) await check();
      return failed;
    } finally {
      finishing.value = false;
    }
  }
}
