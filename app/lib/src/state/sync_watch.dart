// The Server side's sync as the sidebar's sync mark shows it (docs/03 §4; the React app's
// syncStatus.js): asked once the Server side shows, then kept current by `sync-status`
// events.
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../rust/api/settings.dart';
import 'settings_part.dart';

// What the mark shows: `attention` when the user has something to do.
enum SyncLook { syncing, offline, attention, synced }

// The mark's look and why: `problem` says what needs the user, for `attention`, and `fix` where
// in Settings they put it right.
@immutable
class SyncView {
  const SyncView(this.look, {this.problem, this.fix, this.lastSynced});

  final SyncLook look;
  final String? problem;
  final SettingsPart? fix;
  // Unix seconds of the last finished round, if any.
  final int? lastSynced;

  @override
  bool operator ==(Object other) =>
      other is SyncView &&
      other.look == look &&
      other.problem == problem &&
      other.fix == fix &&
      other.lastSynced == lastSynced;

  @override
  int get hashCode => Object.hash(look, problem, fix, lastSynced);
}

// What to show for `status`, as the React app's syncView; null when there is nothing to say.
SyncView? syncView(SyncStatus? status) {
  if (status == null) return null;
  final last = status.lastSynced;
  return switch ((status.state, status.reach)) {
    (SyncState.syncing, _) => SyncView(SyncLook.syncing, lastSynced: last),
    (SyncState.updateRequired, _) => SyncView(
      SyncLook.attention,
      problem: 'Update CortexMD to keep syncing',
      fix: SettingsPart.updates,
      lastSynced: last,
    ),
    (_, SyncReach.refused) => SyncView(
      SyncLook.attention,
      problem: 'This device isn’t syncing. Sign it in again to keep your Synced pages up to date.',
      fix: SettingsPart.signIn,
      lastSynced: last,
    ),
    (SyncState.failed, _) => SyncView(
      SyncLook.attention,
      problem: 'Couldn’t sync. CortexMD tries again when you change something or come back to it.',
      fix: SettingsPart.server,
      lastSynced: last,
    ),
    (_, SyncReach.offline) => SyncView(SyncLook.offline, lastSynced: last),
    _ when last != null => SyncView(SyncLook.synced, lastSynced: last),
    _ => null,
  };
}

class SyncWatch {
  SyncWatch(this._ask);

  final Future<SyncStatus> Function() _ask;
  final _view = ValueNotifier<SyncView?>(null);
  var _asked = false;
  var _heard = false;

  ValueListenable<SyncView?> get view => _view;

  // Asks once; an event heard first is newer than the answer.
  Future<void> ask() async {
    if (_asked) return;
    _asked = true;
    try {
      final first = await _ask();
      if (!_heard) _view.value = syncView(first);
    } on Object catch (error) {
      // The next `sync-status` event says it.
      debugPrint('Couldn’t read sync’s status: $error');
    }
  }

  // A `sync-status` event's payload: `{ reach, state, lastSynced }`.
  void heard(String payload) {
    final status = _parse(payload);
    if (status == null) return;
    _heard = true;
    _view.value = syncView(status);
  }

  static SyncStatus? _parse(String payload) {
    final decoded = jsonDecode(payload);
    if (decoded is! Map) return null;
    final state = SyncState.values.asNameMap()[decoded['state']];
    if (state == null) return null;
    final last = decoded['lastSynced'];
    return SyncStatus(
      reach: SyncReach.values.asNameMap()[decoded['reach']],
      state: state,
      lastSynced: last is int ? last : null,
    );
  }
}
