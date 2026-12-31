import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import 'src/core/backend.dart';
import 'src/core/device_store.dart';
import 'src/core/link_handler.dart';
import 'src/core/os_links.dart';
import 'src/core/spell_calls.dart';
import 'src/core/start_paths.dart';
import 'src/rust/api/app.dart';
import 'src/rust/frb_generated.dart';
import 'src/state/updates.dart';
import 'src/ui/app.dart';
import 'src/ui/kit/font_licences.dart';
import 'src/ui/kit/wheel_scroll.dart';

// A `cortexmd://` invite or sign-in link the OS opened CortexMD with, or hands it later,
// waits for the Join sheet.
Future<void> main(List<String> args) async {
  _AppBinding();
  registerFontLicences();
  await RustLib.init();
  final links = OsLinks(args);
  if (Platform.isAndroid) unawaited(links.askForLaunchLink());
  // Release builds only, so a dev or test run never takes the links from the installed app.
  if (Platform.isLinux && kReleaseMode) {
    unawaited(registerLinkHandler(Platform.environment, Platform.resolvedExecutable));
  }
  runApp(
    CortexMdApp(
      start: () async {
        final backend = await startRust(await platformStartPaths());
        links.deliverTo(backend.people.joinLinkArrived);
        return backend;
      },
      // Releases are built for these two (docs/agent/auto-update-plan.md).
      updates: Platform.isLinux || Platform.isWindows ? UpdateController.new : null,
    ),
  );
}

// Flutter's binding, with mouse-wheel and trackpad momentum.
class _AppBinding extends WidgetsFlutterBinding with MomentumBinding {}

// app-core started with `paths`; tests and benches pass a throwaway folder, isolated.
Future<Backend> startRust(StartPaths paths) async {
  final store = FileDeviceStore(File('${paths.dataDir}${Platform.pathSeparator}window.json'));
  return RustBackend(await CortexApp.start(paths: paths), store, RustSpellCalls(paths.dataDir));
}
