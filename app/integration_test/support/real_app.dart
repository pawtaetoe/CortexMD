// Starts the real app over app-core in a throwaway home folder, so the real vault
// (~/CortexMD) and the app's own data are never touched.
import 'dart:io';

import 'package:cortexmd/main.dart';
import 'package:cortexmd/src/core/backend.dart';
import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/core/spell_calls.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/rust/frb_generated.dart';
import 'package:cortexmd/src/state/sidebar_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

// The app window's X class, which GTK takes from APPLICATION_ID (linux/CMakeLists.txt); an
// xdotool search pattern.
const appWindowClass = r'^md\.cortex\.app$';

// A temp home holding an empty `CortexMD` vault folder, removed after the test.
Directory throwawayHome() {
  final home = Directory.systemTemp.createTempSync('cortexmd-app-');
  Directory('${home.path}/CortexMD').createSync();
  addTearDown(() => home.deleteSync(recursive: true));
  return home;
}

// app-core with every page at `rights`, as a space role or share level would set them.
class _RightsBackend extends RustBackend {
  _RightsBackend(super.app, super.device, super.spell, this.rights);

  final PageRights rights;

  @override
  PageRights pageRights(String path) => rights;
}

// Pumps the app over `home`, wrapped in `boundary` for screenshots, and waits until the
// sidebar lists the vault (the first open indexes it all). With `rights`, every page has
// them, as on a shared page. With `credentialStore`, secrets go to the OS store, for a
// Simulator only, as it would touch a desktop user's keyring.
Future<Workspace> startRealApp(
  WidgetTester tester,
  Directory home, {
  Key? boundary,
  PageRights? rights,
  bool credentialStore = false,
}) async {
  if (!RustLib.instance.initialized) await RustLib.init();
  final paths = StartPaths(
    dataDir: '${home.path}/data',
    cacheDir: '${home.path}/cache',
    home: home.path,
    defaultVault: '${home.path}/CortexMD',
    // No OS keyring and no agent endpoint, so runs never touch the user's or each other's.
    isolated: !credentialStore,
  );
  await tester.pumpWidget(
    RepaintBoundary(
      key: boundary,
      child: CortexMdApp(
        start: () async {
          if (rights == null) return startRust(paths);
          final store = FileDeviceStore(File('${paths.dataDir}/window.json'));
          return _RightsBackend(
            await CortexApp.start(paths: paths),
            store,
            RustSpellCalls(paths.dataDir),
            rights,
          );
        },
      ),
    ),
  );
  final deadline = DateTime.now().add(const Duration(minutes: 3));
  while (true) {
    await tester.pump(const Duration(milliseconds: 100));
    final shell = find.byType(Shell);
    if (shell.evaluate().isNotEmpty) {
      final workspace = tester.widget<Shell>(shell).workspace;
      if (workspace.sidebar.status.value == TreesStatus.ready) return workspace;
    }
    if (DateTime.now().isAfter(deadline)) throw StateError('The vault did not open in time.');
  }
}
