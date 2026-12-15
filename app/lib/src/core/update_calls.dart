// Desktop updates through app-core's updater (docs/agent/auto-update-plan.md). Each call
// throws a BridgeError in words for the user when it fails.
import '../rust/api/app.dart';
import '../rust/api/updates.dart';

abstract interface class UpdateCalls {
  // The newest release when it is newer than this version, else null.
  Future<UpdateOffer?> check();

  // Downloads and verifies the version the last check found.
  Future<void> download();

  // Installs the downloaded version and restarts into it; returns only when that failed.
  Future<void> install();
}

class RustUpdateCalls implements UpdateCalls {
  RustUpdateCalls(this._app);

  final CortexApp _app;

  @override
  Future<UpdateOffer?> check() => _app.checkForUpdate();

  @override
  Future<void> download() => _app.downloadUpdate();

  @override
  Future<void> install() => _app.installUpdate();
}
