// Desktop updates (docs/agent/auto-update-plan.md): a quiet check 10 s after launch and then
// daily, while "Check for updates automatically" is on, or when Check for updates is pressed.
// A newer version downloads in the background; a notice then offers Restart to update or
// Later, which hides it until the next launch. Copies that can't install themselves are told
// where to download instead. Failures stay silent unless the check was asked for.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/updates.dart';
import 'notices.dart';

const _automaticKey = 'update-check';
// When a check last went through, in milliseconds since the epoch.
const _checkedKey = 'update-checked';

sealed class UpdateState {
  const UpdateState();
}

// No check has run since launch.
class UpdateIdle extends UpdateState {
  const UpdateIdle();
}

class UpdateChecking extends UpdateState {
  const UpdateChecking();
}

class UpdateCurrent extends UpdateState {
  const UpdateCurrent();
}

class UpdateDownloading extends UpdateState {
  const UpdateDownloading(this.version);

  final String version;
}

// Downloaded and verified: Restart to update installs it.
class UpdateReady extends UpdateState {
  const UpdateReady(this.version);

  final String version;
}

class UpdateRestarting extends UpdateState {
  const UpdateRestarting(this.version);

  final String version;
}

// Out, for this copy to download by hand from `page`.
class UpdateOut extends UpdateState {
  const UpdateOut(this.version, this.page, {this.failure});

  final String version;
  final String page;
  // Why the download the user asked for failed.
  final String? failure;
}

// An asked-for check or an install failed, in words for the user.
class UpdateFailed extends UpdateState {
  const UpdateFailed(this.words);

  final String words;
}

class UpdateController {
  UpdateController(
    this._backend, {
    this.firstCheck = const Duration(seconds: 10),
    this.every = const Duration(hours: 24),
  }) : automatic = ValueNotifier(_backend.device.read(_automaticKey) != false);

  final Backend _backend;
  final Duration firstCheck;
  final Duration every;
  final ValueNotifier<bool> automatic;
  final state = ValueNotifier<UpdateState>(const UpdateIdle());
  Timer? _timer;
  // Later was pressed: no more notices until the next launch.
  var _later = false;
  Notices? _notices;
  Future<bool> Function()? _saveFirst;

  // When a check last went through, kept across launches.
  DateTime? get lastChecked => switch (_backend.device.read(_checkedKey)) {
    final int at => DateTime.fromMillisecondsSinceEpoch(at),
    _ => null,
  };

  void start() {
    _timer = Timer(firstCheck, _onSchedule);
  }

  void _onSchedule() {
    _timer = Timer(every, _onSchedule);
    if (automatic.value) unawaited(check(asked: false));
  }

  // Where notices show and how to save before restarting, for the vault now open.
  void showIn(Notices notices, {required Future<bool> Function() saveFirst}) {
    _notices = notices;
    _saveFirst = saveFirst;
    _tell();
  }

  void setAutomatic(bool on) {
    automatic.value = on;
    _backend.device.write(_automaticKey, on);
  }

  // Checks now, then downloads a newer version this copy can install.
  Future<void> check({bool asked = true}) async {
    final before = state.value;
    if (before is UpdateChecking ||
        before is UpdateDownloading ||
        before is UpdateReady ||
        before is UpdateRestarting) {
      return;
    }
    state.value = const UpdateChecking();
    final UpdateOffer? offer;
    try {
      offer = await _backend.updates.check();
    } on Object catch (error) {
      final words = _failed(error, asked: asked);
      state.value = words == null ? before : UpdateFailed(words);
      return;
    }
    _backend.device.write(_checkedKey, DateTime.now().millisecondsSinceEpoch);
    if (offer == null) {
      state.value = const UpdateCurrent();
      return;
    }
    if (!offer.installsHere) {
      state.value = UpdateOut(offer.version, offer.releasePage);
      _tell();
      return;
    }
    state.value = UpdateDownloading(offer.version);
    try {
      await _backend.updates.download();
    } on Object catch (error) {
      state.value = UpdateOut(
        offer.version,
        offer.releasePage,
        failure: _failed(error, asked: asked),
      );
      return;
    }
    state.value = UpdateReady(offer.version);
    _tell();
  }

  // What went wrong, for the user who asked; a quiet check only logs it.
  String? _failed(Object error, {required bool asked}) {
    final words = failureWords(error);
    if (asked) return words;
    debugPrint('Couldn’t update: $words');
    return null;
  }

  // Saves what was typed and what the window keeps, then installs and restarts.
  Future<void> restart() async {
    final ready = state.value;
    if (ready is! UpdateReady) return;
    state.value = UpdateRestarting(ready.version);
    if (!await (_saveFirst?.call() ?? Future.value(true))) {
      state.value = ready;
      _notices?.error(
        'Couldn’t save what you typed, so CortexMD didn’t restart. Your edits are still there.',
      );
      return;
    }
    await _backend.device.flush();
    try {
      await _backend.updates.install();
    } on Object catch (error) {
      state.value = UpdateFailed(failureWords(error));
      _notices?.error(failureWords(error));
    }
  }

  Future<void> openReleasePage() async {
    if (state.value case UpdateOut(:final page)) {
      try {
        await _backend.openGitHubLink(page);
      } on Object catch (error) {
        _notices?.error(failureWords(error));
      }
    }
  }

  // The notice for a version ready or out, unless Later was pressed.
  void _tell() {
    final notices = _notices;
    if (notices == null || _later) return;
    switch (state.value) {
      case UpdateReady(:final version):
        notices.say(
          'CortexMD $version is ready.',
          actionLabel: 'Restart to update',
          action: restart,
          closeLabel: 'Later',
          onClosed: _onLater,
        );
      case UpdateOut(:final version):
        notices.say(
          'CortexMD $version is out.',
          actionLabel: 'Download',
          action: openReleasePage,
          closeLabel: 'Later',
          onClosed: _onLater,
        );
      default:
    }
  }

  void _onLater() => _later = true;

  void dispose() {
    _timer?.cancel();
    automatic.dispose();
    state.dispose();
  }
}
