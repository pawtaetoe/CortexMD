// Keeps what is written for one pull request's review on this device until GitHub has it, a
// note at a time, under the signed-in account. Writes wait a moment, so typing writes once a
// pause, and go out one after another, so a discarded note never comes back.
import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/github_calls.dart';
import '../rust/api/app.dart';
import '../rust/api/github_pulls.dart';

const _quiet = Duration(milliseconds: 400);
const _noAccount = 'CortexMD doesn’t know which GitHub account this is.';

// The kinds of note, as kept on the device.
const notePending = 'pending';
const noteTyping = 'typing';
const noteReply = 'reply';
const noteSummary = 'summary';
// Kept from before a send until GitHub answers it: found later, the send may have gone through.
const noteSending = 'sending';

final _random = Random.secure();

// Unlike any other window's.
String newNoteId() =>
    [for (var at = 0; at < 4; at++) _random.nextInt(1 << 32).toRadixString(16).padLeft(8, '0')]
        .join();

class ReviewKeeper {
  ReviewKeeper(this._github, this._pull);

  final GitHubCalls _github;
  final String _pull;
  String? _account;
  // The token the words here were written under, by Rust's number; null until it is read. It
  // tells them apart while GitHub hasn't said whose the token is.
  int? _signIn;
  // What isn't written yet, by note id; null deletes the note.
  final _waiting = <String, ReviewNote?>{};
  // What is being written now.
  var _writing = const <String, ReviewNote?>{};
  // The notes the device has or is about to have; any other needs no deleting.
  final _known = <String>{};
  // The deleted ones: a read asked for before still answers with them.
  final _dropped = <String>{};
  // Why the last write failed; null once all is kept.
  final failure = ValueNotifier<String?>(null);
  Timer? _soon;
  var _last = Future<void>.value();

  String? get account => _account;

  int? get signIn => _signIn;

  // Whether words here aren't on the device.
  bool get _unkept => [
    ..._waiting.values,
    ..._writing.values,
  ].any((note) => note != null && note.kind != noteSending);

  // Whether a send must wait for the note `id`. While the account isn't known nothing is kept,
  // so nothing can come back to be sent again.
  bool lacks(String id) => _signIn == null || (_account != null && _waiting.containsKey(id));

  // The kept notes not here yet, oldest first. `same` unless the words here are another
  // account's, which are then forgotten; `lost` when the device didn't have all of those. With
  // `adopt`, words written before any read worked belong to the token this one names.
  Future<({List<ReviewNote> notes, bool same, bool lost})> read({bool adopt = false}) async {
    final kept = await _github.reviewNotes(_pull);
    if (adopt) _signIn ??= kept.signIn;
    final same = _account == null ? kept.signIn == _signIn : kept.account == _account;
    final lost = !same && forget();
    _account = kept.account;
    _signIn = kept.signIn;
    final notes = [
      ...kept.notes.where((note) => !_dropped.contains(note.id) && _known.add(note.id)),
    ];
    return (notes: notes, same: same, lost: lost);
  }

  // Whoever it was isn't signed in any more, so nothing that waits is written for the next one.
  // Whether words were lost by it.
  bool forget() {
    final lost = _unkept;
    _account = null;
    _signIn = null;
    _waiting.clear();
    _known.clear();
    _dropped.clear();
    failure.value = null;
    return lost;
  }

  void put(ReviewNote note) {
    _known.add(note.id);
    _dropped.remove(note.id);
    _wait(note.id, note);
  }

  void drop(String id) {
    if (!_known.remove(id)) return;
    _dropped.add(id);
    _wait(id, null);
  }

  void _wait(String id, ReviewNote? note) {
    _waiting[id] = note;
    _soon?.cancel();
    _soon = Timer(_quiet, flush);
  }

  // Writes what waits now; whether all of it is kept.
  Future<bool> flush() async {
    _soon?.cancel();
    await (_last = _last.then((_) => _write()));
    return _waiting.isEmpty;
  }

  Future<void> _write() async {
    if (_waiting.isEmpty) return;
    final String? account;
    try {
      if (_account == null) {
        final now = await _github.reviewNotes(_pull);
        // None yet when every read before failed.
        _signIn ??= now.signIn;
        // Another token's account isn't the one that wrote these.
        if (now.signIn == _signIn) _account = now.account;
      }
      account = _account;
      if (account == null) throw const BridgeError(code: 'POLICY_DENIED', message: _noAccount);
    } on Object catch (error) {
      failure.value = failureWords(error);
      return;
    }
    String? failed;
    final writing = _writing = Map.of(_waiting);
    _waiting.clear();
    for (final MapEntry(key: id, value: note) in writing.entries) {
      try {
        await (note == null
            ? _github.dropReviewNote(account, _pull, id)
            : _github.keepReviewNote(account, _pull, note));
      } on Object catch (error) {
        failed = failureWords(error);
        // Tried again with the next change, unless a newer one waits already.
        if (_account == account && !_waiting.containsKey(id)) _waiting[id] = note;
      }
    }
    _writing = const {};
    // Another account's by now: its words aren't on screen any more.
    if (_account == account) failure.value = failed;
  }
}
