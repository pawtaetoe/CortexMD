// Screenshots of the shell over a copy of SHOT_VAULT, written to SHOT_DIR, light then dark:
// shell-<theme>.png with the page at SHOT_PAGE open (its parent unfolded) and a notice,
// palette-<theme>.png searching SHOT_QUERY, and settings-<theme>.png. Skips when
// SHOT_VAULT, SHOT_DIR or SHOT_PAGE is unset (README).
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import 'support/real_app.dart';

const _settle = Duration(milliseconds: 600);

void _copy(Directory from, Directory to) {
  for (final entity in from.listSync(recursive: true)) {
    final path = to.path + entity.path.substring(from.path.length);
    if (entity is Directory) Directory(path).createSync(recursive: true);
    if (entity is File) {
      File(path).parent.createSync(recursive: true);
      entity.copySync(path);
    }
  }
}

Future<void> _shoot(GlobalKey boundary, String path) async {
  final render = boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final image = await render.toImage();
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  File(path).writeAsBytesSync(png!.buffer.asUint8List());
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final vault = Platform.environment['SHOT_VAULT'];
  final out = Platform.environment['SHOT_DIR'];

  testWidgets('screenshots of the shell', (tester) async {
    final home = throwawayHome();
    _copy(Directory(vault!), Directory('${home.path}/CortexMD'));
    final boundary = GlobalKey();
    final workspace = await startRealApp(tester, home, boundary: boundary);

    final page = Platform.environment['SHOT_PAGE']!;
    final folder = page.lastIndexOf('/');
    if (folder > 0) workspace.sidebar.toggle(page.substring(0, folder));
    await tester.pump(_settle);
    final title = page.substring(folder + 1).replaceAll('.md', '');
    // Typing through the test's own text input, as the live binding has none.
    tester.testTextInput.register();

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      final name = theme.name;
      workspace.appearance.setTheme(theme);
      for (final notice in workspace.notices.shown.value) {
        workspace.notices.dismiss(notice.id);
      }
      workspace.tabs.select(workspace.tabs.tabs.value.first.id);
      await workspace.openPage(page, title);
      workspace.notices.say(
        'Moved $title inside Projects.',
        actionLabel: 'Undo',
        action: () async {},
      );
      await tester.pump(_settle);
      await _shoot(boundary, '$out/shell-$name.png');

      workspace.palette.show();
      await tester.pump(_settle);
      await tester.enterText(
        find.byType(CommandPalette),
        Platform.environment['SHOT_QUERY'] ?? 'a',
      );
      await tester.pump(_settle);
      await _shoot(boundary, '$out/palette-$name.png');
      workspace.palette.hide();

      workspace.openSettings();
      await tester.pump(_settle);
      await _shoot(boundary, '$out/settings-$name.png');
    }
  }, skip: vault == null || out == null || Platform.environment['SHOT_PAGE'] == null);
}
