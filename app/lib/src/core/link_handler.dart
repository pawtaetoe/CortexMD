// Makes this CortexMD open `cortexmd://` links on Linux, as the Tauri app did for its
// AppImage: a hidden desktop entry in the user's applications folder, under the Tauri app's
// file name so the old app stops taking them, then xdg-mime. Unpacked tar.gz builds and
// AppImages have no installer to do it.
import 'dart:io';

import 'start_paths.dart';

const handlerFile = 'cortexmd-handler.desktop';
const _linkType = 'x-scheme-handler/cortexmd';

// Runs a desktop tool; tests pass their own.
typedef RunTool = Future<void> Function(String tool, List<String> args);

// The desktop entry for `exec`, or None when the path can't be written in one safely.
String? handlerEntry(String exec) {
  if (RegExp(r'["`$\\\n]').hasMatch(exec)) return null;
  final quoted = exec.replaceAll('%', '%%');
  return '[Desktop Entry]\n'
      'Type=Application\n'
      'Name=CortexMD\n'
      'Exec="$quoted" %u\n'
      'Terminal=false\n'
      'NoDisplay=true\n'
      'MimeType=$_linkType;\n';
}

// Writes the entry when it differs and makes it the default; a failure is logged, as links
// are a convenience the app works without.
Future<void> registerLinkHandler(
  Map<String, String> env,
  String executable, {
  RunTool run = _runTool,
}) async {
  final dataHome = xdgDataHome(env);
  final entry = handlerEntry(env['APPIMAGE'] ?? executable);
  if (dataHome == null || entry == null) return;
  final folder = Directory('$dataHome/applications');
  final file = File('${folder.path}/$handlerFile');
  try {
    if (file.existsSync() && file.readAsStringSync() == entry) return;
    await folder.create(recursive: true);
    await file.writeAsString(entry, flush: true);
    await run('update-desktop-database', [folder.path]);
    await run('xdg-mime', ['default', handlerFile, _linkType]);
  } on Object catch (error) {
    stderr.writeln('cortexmd:// links won’t open CortexMD: $error');
  }
}

Future<void> _runTool(String tool, List<String> args) async {
  try {
    final result = await Process.run(tool, args);
    if (result.exitCode != 0) stderr.writeln('$tool failed: ${result.stderr}');
  } on ProcessException catch (error) {
    // update-desktop-database isn't on every system; the cache is only a speed-up.
    stderr.writeln('$tool didn’t run: ${error.message}');
  }
}
