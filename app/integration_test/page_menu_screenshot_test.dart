// Screenshots of the page menu in SHOT_DIR, light then dark, over the test fakes:
// page-menu-<theme>.png (a Server page's ⋯), row-menu-<theme>.png (a right-click on a row)
// and move-picker-<theme>.png. Skips when SHOT_DIR is unset (README).
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:flutter/gestures.dart';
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

// Closes the open menu or dialog by its route, as a click outside it would.
Future<void> _escape(WidgetTester tester) async {
  await tester.binding.handlePopRoute();
  await tester.pump(_settle);
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final out = Platform.environment['SHOT_DIR'];

  testWidgets('screenshots of the page menu, a row\'s menu and Move to…', (tester) async {
    final backend = FakeBackend(paired: true);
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

      await workspace.openPage('server:Roadmap.md', 'Roadmap');
      await tester.pump(_settle);
      await tester.tap(find.bySemanticsLabel('Page menu'));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/page-menu-$name.png');
      await _escape(tester);

      final row = find.descendant(of: find.byType(Sidebar), matching: find.text('Reading list'));
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: tester.getCenter(row));
      await tester.pump(_settle);
      await tester.tap(row, buttons: kSecondaryMouseButton, kind: PointerDeviceKind.mouse);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/row-menu-$name.png');

      await tester.tap(find.text('Move to…').last);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/move-picker-$name.png');
      await _escape(tester);
      await mouse.removePointer();
    }
  }, skip: out == null);
}
