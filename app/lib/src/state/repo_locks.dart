// The read-only lock on GitHub repositories (github-lock plan): which repositories take
// writes now. App-core refuses writes to a read-only one; this only lets the window show it.
// An unlock lasts 30 minutes, so one timer reads the locks again when the first one ends.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/github_calls.dart';
import '../rust/api/github.dart';

class RepoLocks {
  RepoLocks(this._github);

  final GitHubCalls _github;
  // Each repository's lock by its lower-case name, as GitHub matches names.
  final states = ValueNotifier<Map<String, RepoLockState>>(const {});
  // Repositories asked about beyond the linked ones, such as one open in Manage repository.
  final _watched = <String>{};
  Timer? _expiry;
  var _disposed = false;

  RepoLockState? of(String repo) => states.value[_key(repo)];

  // Unknown until first read, and so read-only, as app-core starts.
  bool editable(String repo) => of(repo)?.editable ?? false;

  // Reads every linked repository's lock, and the watched ones'.
  Future<void> read() async {
    try {
      _replace(await _github.lockState(_watched.toList()));
    } on Object catch (error) {
      debugPrint('Couldn’t read the repository locks: ${failureWords(error)}');
    }
  }

  // Keeps `repo`'s lock known, reading it now if it isn't yet.
  void watch(String repo) {
    if (_watched.add(repo) && of(repo) == null) unawaited(read());
  }

  // Editable for 30 minutes; throws the words of what refused it.
  Future<void> unlock(String repo) async => _put(await _github.unlock(repo));

  Future<void> lock(String repo) async => _put(await _github.lock(repo));

  Future<void> setAlwaysEditable(String repo, {required bool always}) async =>
      _put(await _github.setAlwaysEditable(repo, always: always));

  // Ends the expiry timer; `states` stays readable for views still showing as the app closes.
  void dispose() {
    _disposed = true;
    _expiry?.cancel();
  }

  static String _key(String repo) => repo.toLowerCase();

  void _put(RepoLockState state) => _publish({...states.value, _key(state.repo): state});

  void _replace(List<RepoLockState> read) =>
      _publish({for (final state in read) _key(state.repo): state});

  void _publish(Map<String, RepoLockState> next) {
    if (_disposed) return;
    if (!mapEquals(next, states.value)) states.value = next;
    _scheduleExpiry();
  }

  // One timer, for the unlock that ends first; a second's grace so app-core agrees it ended.
  void _scheduleExpiry() {
    _expiry?.cancel();
    final ends = [for (final state in states.value.values) ?state.unlockedUntil];
    if (ends.isEmpty) return;
    final first = ends.reduce((a, b) => a < b ? a : b);
    final left = DateTime.fromMillisecondsSinceEpoch(first * 1000).difference(DateTime.now());
    _expiry = Timer(left.isNegative ? Duration.zero : left + const Duration(seconds: 1), read);
  }
}

// "29 min", or "under a minute", left of an unlock ending at `until` unix seconds.
String unlockLeftWords(int until, DateTime now) {
  final left = DateTime.fromMillisecondsSinceEpoch(until * 1000).difference(now);
  if (left.inMinutes < 1) return 'under a minute';
  return '${left.inMinutes} min';
}
