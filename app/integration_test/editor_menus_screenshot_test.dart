// Screenshots of the editor's menus in SHOT_DIR, light then dark, over the test fakes:
// turn-into-<theme>.png (the toolbar's Turn into), block-menu-<theme>.png (a heading's
// block menu) and folded-<theme>.png (a folded heading). Skips when SHOT_DIR is unset.
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/block_handle.dart';
import 'package:cortexmd/src/editor/widgets/format_toolbar.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/support/fake_backend.dart';
import '../test/support/tiptap.dart';

const _settle = Duration(milliseconds: 600);

Map<String, Object?> _heading(String value, int level) =>
    node('heading', [text(value)], {'level': level});

Future<void> _shoot(GlobalKey boundary, String path) async {
  final render = boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final image = await render.toImage();
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  File(path).writeAsBytesSync(png!.buffer.asUint8List());
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final out = Platform.environment['SHOT_DIR'];

  testWidgets('screenshots of Turn into, the block menu and a folded heading', (tester) async {
    final backend = FakeBackend(paired: true);
    backend.bodies['Journal.md'] = jsonEncode(
      doc([
        _heading('Garden', 1),
        p('Plant the beans after the last frost.'),
        _heading('Seeds', 2),
        p('Runner beans, sweet peas and chard.'),
        p('Order before March.'),
        _heading('Kitchen', 1),
        p('Fix the shelf above the sink.'),
      ]),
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
    await workspace.openPage('Journal.md', 'Journal');
    await tester.pump(_settle);
    final editor = tester.widget<LineRow>(find.byType(LineRow).first).editor;

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      final name = theme.name;
      workspace.appearance.setTheme(theme);
      await tester.pump(_settle);

      final line = editor.idAt(1);
      editor.setSelection(DocSelection(DocPosition(line, 0), DocPosition(line, 15)));
      await tester.pump(_settle);
      await tester.tap(
        find.descendant(of: find.byType(ToolbarCard), matching: find.text('Turn into')),
      );
      await tester.pump(_settle);
      await _shoot(boundary, '$out/turn-into-$name.png');
      editor.closePanel();
      editor.setSelection(DocSelection.collapsed(DocPosition(line, 0)));
      await tester.pump(_settle);

      editor.hoveredLine.value = editor.idAt(2);
      await tester.pump(_settle);
      await tester.tap(find.byType(BlockHandle).at(2));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/block-menu-$name.png');
      editor.closePanel();

      editor.toggleFold(editor.idAt(2));
      editor.hoveredLine.value = editor.idAt(0);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/folded-$name.png');
      editor.toggleFold(editor.idAt(2));
      editor.hoveredLine.value = null;
      await tester.pump(_settle);
    }
  }, skip: out == null);
}
