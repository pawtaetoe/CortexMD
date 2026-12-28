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
  // What isn't written yet, by note id; null deletes the note.
  final _waiting = <String, ReviewNote?>{};
  // The notes the device has or is about to have; any other needs no deleting.
  final _known = <String>{};
  // Why the last write failed; null once all is kept.
  final failure = ValueNotifier<String?>(null);
  Timer? _soon;
  var _last = Future<void>.value();

  String? get account => _account;

  // The kept notes, oldest first. What waited for another account is dropped; what waited for
  // the account to be known is kept under it.
  Future<List<ReviewNote>> read() async {
    final kept = await _github.reviewNotes(_pull);
    if (kept.account != _account) forgetAccount();
    _account = kept.account;
    _known.addAll([for (final note in kept.notes) note.id]);
    return kept.notes;
  }

  // Whoever it was isn't signed in any more, so nothing that waits is written for the next one.
  void forgetAccount() {
    if (_account == null) return;
    _account = null;
    _waiting.clear();
    failure.value = null;
  }

  void put(ReviewNote note) {
    _known.add(note.id);
    _wait(note.id, note);
  }

  void drop(String id) {
    if (_known.remove(id)) _wait(id, null);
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
      account = _account ??= (await _github.reviewNotes(_pull)).account;
      if (account == null) throw const BridgeError(code: 'POLICY_DENIED', message: _noAccount);
    } on Object catch (error) {
      failure.value = failureWords(error);
      return;
    }
    String? failed;
    final writing = Map.of(_waiting);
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
    // Another account's by now: its words aren't on screen any more.
    if (_account == account) failure.value = failed;
  }
}
