// Screenshots of the page header and sidebar parts React had, in SHOT_DIR, light then dark,
// over the test fakes: properties-status-<theme>.png (the status menu open over the tags),
// properties-date-<theme>.png (the date picker), page-art-<theme>.png (icon and cover),
// read-only-<theme>.png (the read-only vault's banner), search-<theme>.png (search results
// with snippets) and template-<theme>.png (the New from template dialog).
// Skips when SHOT_DIR is unset (README).
import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/sidebar_search.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/support/fake_backend.dart';

const _settle = Duration(milliseconds: 600);

Future<void> _shoot(GlobalKey boundary, String path) async {
  final render = boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final image = await render.toImage();
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  File(path).writeAsBytesSync(png!.buffer.asUint8List());
}

// Closes the open menu or dialog, never the window.
Future<void> _escape(WidgetTester tester) async {
  await Navigator.of(tester.element(find.byType(Shell))).maybePop();
  await tester.pump(_settle);
}

// Presses the control screen readers name `label`, as a click on it would.
Future<void> _press(WidgetTester tester, Pattern label) async {
  final control = find.ancestor(of: find.bySemanticsLabel(label), matching: find.byType(Pressable));
  tester.widget<Pressable>(control.first).onPressed!();
  await tester.pump(_settle);
}

// A soft dawn gradient for the cover, written as a PNG.
Future<String> _coverImage(String dir) async {
  final recorder = ui.PictureRecorder();
  const size = Size(1600, 500);
  Canvas(recorder).drawRect(
    Offset.zero & size,
    Paint()
      ..shader = ui.Gradient.linear(
        Offset.zero,
        Offset(size.width, size.height),
        const [Color(0xFFFDE68A), Color(0xFFF9A8D4), Color(0xFF93C5FD)],
        const [0, 0.5, 1],
      ),
  );
  final image = await recorder.endRecording().toImage(1600, 500);
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  final path = '$dir/cover-source.png';
  File(path).writeAsBytesSync(png!.buffer.asUint8List());
  return path;
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final out = Platform.environment['SHOT_DIR'];

  testWidgets('screenshots of properties, page art, banners, search and templates', (tester) async {
    final backend = FakeBackend(paired: true);
    backend.pages['local']!.addAll({
      'Garden.md': 'Garden',
      'Templates/Meeting notes.md': 'Meeting notes',
    });
    backend.properties['Journal.md'] = {
      'status': 'review',
      'tags': ['writing', 'weekly', 'ideas'],
      'date': '2026-12-09',
      'time': '09:30',
    };
    backend.properties['Garden.md'] = {'icon': '🌱', 'cover': 'dawn.png'};
    backend.properties['Reading list.md'] = {
      'status': 'active',
      'tags': ['books'],
    };
    final cover = await _coverImage(out ?? Directory.systemTemp.path);
    backend.attachments['dawn.png'] = Attachment(
      path: cover,
      size: BigInt.from(File(cover).lengthSync()),
    );
    final boundary = GlobalKey();
    tester.view
      ..physicalSize = const Size(1440, 900)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      RepaintBoundary(
        key: boundary,
        child: CortexMdApp(start: () async => backend),
      ),
    );
    await tester.pump(_settle);
    final workspace = tester.widget<Shell>(find.byType(Shell)).workspace;
    await workspace.refreshTrees();

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      final name = theme.name;
      workspace.appearance.setTheme(theme);

      await workspace.openPage('Journal.md', 'Journal');
      await tester.pump(_settle);
      await _press(tester, RegExp('^Status: Review'));
      await _shoot(boundary, '$out/properties-status-$name.png');
      await _escape(tester);
      await _press(tester, RegExp('^Date: '));
      await _shoot(boundary, '$out/properties-date-$name.png');
      await _escape(tester);

      await workspace.openPage('Garden.md', 'Garden');
      await tester.pump(_settle);
      await _shoot(boundary, '$out/page-art-$name.png');

      workspace.sidebar.search('body of');
      await tester.pump(searchDelay);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/search-$name.png');
      workspace.sidebar.search('');
      await tester.pump(_settle);

      unawaited(workspace.nameFromTemplate!('Templates/Meeting notes.md', 'Meeting notes'));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/template-$name.png');
      await _escape(tester);
    }

    // A page first opened once the vault is read-only, as one is from the start.
    workspace.vaultReadOnly.value = true;
    await workspace.refreshTrees();
    await workspace.openPage('Reading list.md', 'Reading list');
    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      workspace.appearance.setTheme(theme);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/read-only-${theme.name}.png');
    }
  }, skip: out == null);
}
