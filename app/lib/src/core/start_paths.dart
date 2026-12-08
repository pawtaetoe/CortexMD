// Where the app keeps things on this device (docs/03 §5): the platform's app data and cache
// folders, and the default vault, `<home>/CortexMD` on desktop and private to the app on
// mobile, so no storage permission is needed.
import 'dart:io';

import 'package:path_provider/path_provider.dart';

import '../rust/api/app.dart';

const vaultFolder = 'CortexMD';

Future<StartPaths> platformStartPaths() async {
  final data = (await getApplicationSupportDirectory()).path;
  final cache = (await getApplicationCacheDirectory()).path;
  final mobile = Platform.isAndroid || Platform.isIOS;
  final home = mobile ? null : Platform.environment['HOME'] ?? Platform.environment['USERPROFILE'];
  final parent = mobile ? data : home ?? data;
  return StartPaths(
    dataDir: data,
    cacheDir: cache,
    home: home,
    defaultVault: '$parent${Platform.pathSeparator}$vaultFolder',
    isolated: false,
  );
}
