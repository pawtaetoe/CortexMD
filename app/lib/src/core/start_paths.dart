// Where the app keeps things on this device (docs/03 §5): the app data and cache folders the
// Tauri app used, so its settings, vault choice, device id and server copy carry over, and the
// default vault, `<home>/CortexMD` on desktop and the app's own on mobile, so no storage
// permission is needed: private on Android, in Documents on iOS for the Files app.
import 'dart:io';

import 'package:path_provider/path_provider.dart';

import '../rust/api/app.dart';

const vaultFolder = 'CortexMD';

// The Tauri app's identifier, which named its folders on desktop.
const appIdentifier = 'md.cortex.app';

class AppFolders {
  const AppFolders({required this.data, required this.cache});

  final String data;
  final String cache;
}

// The data and cache folders as Tauri resolved them on `os` (the `dirs` crate), from `env`;
// None when the variables they come from are missing.
AppFolders? desktopFolders(String os, Map<String, String> env) {
  String app(String base, String separator) => '$base$separator$appIdentifier';
  final home = env['HOME'];
  switch (os) {
    case 'linux':
      final data = xdgDataHome(env);
      final cache = _xdg(env, 'XDG_CACHE_HOME', '.cache');
      if (data == null || cache == null) return null;
      return AppFolders(data: app(data, '/'), cache: app(cache, '/'));
    case 'windows':
      final data = env['APPDATA'];
      final cache = env['LOCALAPPDATA'];
      if (data == null || cache == null) return null;
      return AppFolders(data: app(data, r'\'), cache: app(cache, r'\'));
    case 'macos':
      if (home == null) return null;
      return AppFolders(
        data: app('$home/Library/Application Support', '/'),
        cache: app('$home/Library/Caches', '/'),
      );
  }
  return null;
}

// The user's data folder on Linux (XDG base directories); None without a home.
String? xdgDataHome(Map<String, String> env) => _xdg(env, 'XDG_DATA_HOME', '.local/share');

// A relative XDG folder is ignored, as the spec says.
String? _xdg(Map<String, String> env, String key, String underHome) {
  final set = env[key];
  if (set != null && set.startsWith('/')) return set;
  final home = env['HOME'];
  return home == null ? null : '$home/$underHome';
}

Future<AppFolders> _platformFolders() async {
  final support = await getApplicationSupportDirectory();
  final cache = (await getApplicationCacheDirectory()).path;
  // Tauri's Android data folder is the app's own, holding path_provider's `files`.
  if (Platform.isAndroid) return AppFolders(data: support.parent.path, cache: cache);
  return desktopFolders(Platform.operatingSystem, Platform.environment) ??
      AppFolders(data: support.path, cache: cache);
}

// The folder the default vault goes in on `os`: the home folder on desktop, the app's own
// data folder on Android, and on iOS the app's Documents, which the Files app shows, while
// the data folder (Library/Application Support) stays hidden.
String vaultParent(String os, {required String data, String? home, String? documents}) =>
    switch (os) {
      'android' => data,
      'ios' => documents ?? data,
      _ => home ?? data,
    };

Future<StartPaths> platformStartPaths() async {
  final folders = await _platformFolders();
  final mobile = Platform.isAndroid || Platform.isIOS;
  final home = mobile ? null : Platform.environment['HOME'] ?? Platform.environment['USERPROFILE'];
  final documents = Platform.isIOS ? (await getApplicationDocumentsDirectory()).path : null;
  final parent = vaultParent(
    Platform.operatingSystem,
    data: folders.data,
    home: home,
    documents: documents,
  );
  return StartPaths(
    dataDir: folders.data,
    cacheDir: folders.cache,
    home: home,
    defaultVault: '$parent${Platform.pathSeparator}$vaultFolder',
    isolated: false,
  );
}
