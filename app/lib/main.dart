import 'package:flutter/widgets.dart';

import 'src/core/backend.dart';
import 'src/core/start_paths.dart';
import 'src/rust/api/app.dart';
import 'src/rust/frb_generated.dart';
import 'src/ui/app.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  runApp(CortexMdApp(start: () async => startRust(await platformStartPaths())));
}

// app-core started with `paths`; tests and benches pass a throwaway folder.
Future<Backend> startRust(StartPaths paths) async =>
    RustBackend(await CortexApp.start(paths: paths));
