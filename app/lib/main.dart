import 'dart:io';

import 'package:flutter/widgets.dart';

import 'src/core/backend.dart';
import 'src/core/device_store.dart';
import 'src/core/spell_calls.dart';
import 'src/core/start_paths.dart';
import 'src/rust/api/app.dart';
import 'src/rust/frb_generated.dart';
import 'src/ui/app.dart';

// A `cortexmd://` invite or sign-in link the OS opened CortexMD with waits for the Join sheet.
Future<void> main(List<String> args) async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  final link = args.where((arg) => arg.startsWith('cortexmd://')).firstOrNull;
  runApp(
    CortexMdApp(
      start: () async {
        final backend = await startRust(await platformStartPaths());
        if (link != null) backend.people.joinLinkArrived(link);
        return backend;
      },
    ),
  );
}

// app-core started with `paths`; tests and benches pass a throwaway folder, isolated.
Future<Backend> startRust(StartPaths paths) async {
  final store = FileDeviceStore(File('${paths.dataDir}${Platform.pathSeparator}window.json'));
  return RustBackend(await CortexApp.start(paths: paths), store, RustSpellCalls(paths.dataDir));
}
