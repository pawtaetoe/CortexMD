// Screenshots of the fourth parity pass in SHOT_DIR, light then dark, over the test fakes:
// palette-groups-<theme>.png (the palette's Recent and Commands, then a search's Pages),
// presence-<theme>.png (a space page others edit: the tree's dots and the header's words),
// table-menu-<theme>.png (a cell's Row and Column menu) and capture-<theme>.png (quick
// capture on a 390×844 phone). Skips when SHOT_DIR is unset (README). Run it in debug: the
// phone's look needs a platform override, which only a debug build takes.
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/phone_nav.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/phone/bottom_nav.dart';
import 'package:cortexmd/src/ui/phone/capture_sheet.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/support/fake_backend.dart';
import '../test/support/tiptap.dart';

const _settle = Duration(milliseconds: 600);

Future<void> _shoot(GlobalKey boundary, String path, {double ratio = 1}) async {
  final render = boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final image = await render.toImage(pixelRatio: ratio);
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  File(path).writeAsBytesSync(png!.buffer.asUint8List());
}

Map<String, Object?> _table() => {
  'type': 'table',
  'content': [
    for (final (kind, cells) in [
      ('tableHeader', ['Book', 'Author', 'Status']),
      ('tableCell', ['Middlemarch', 'George Eliot', 'Reading']),
      ('tableCell', ['The Overstory', 'Richard Powers', 'Next']),
    ])
      {
        'type': 'tableRow',
        'content': [
          for (final cell in cells)
            {
              'type': kind,
              'content': [p(cell)],
            },
        ],
      },
  ],
};

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final out = Platform.environment['SHOT_DIR'];

  testWidgets('screenshots of the palette, presence and the table menu', (tester) async {
    const bea = PageEditor(user: 'bea', name: 'Bea');
    const cai = PageEditor(user: 'cai', name: 'Cai');
    final backend = FakeBackend(paired: true)
      ..bodies['Reading list.md'] = jsonEncode(
        doc([p('Books for the winter, and where each one stands.'), _table()]),
      )
      ..spaceList.add(
        const SpaceInfo(
          slug: 'team',
          name: 'Team',
          role: 'editor',
          agents: 'read_write',
          archived: false,
          members: 3,
          repos: [],
        ),
      )
      ..pages['space:team'] = {
        'space:team:Plans.md': 'Plans',
        'space:team:Launch checklist.md': 'Launch checklist',
        'space:team:Meeting notes.md': 'Meeting notes',
      }
      ..presence['team'] = [
        const PageEditing(path: 'space:team:Plans.md', editors: [bea, cai]),
      ];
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
    backend.eventSink.add(
      AppEvent(
        name: 'presence',
        payload: jsonEncode({
          'slug': 'team',
          'path': 'space:team:Launch checklist.md',
          'users': [
            {'user': 'bea', 'name': 'Bea'},
          ],
        }),
      ),
    );

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      final name = theme.name;
      workspace.appearance.setTheme(theme);

      await workspace.openPage('Journal.md', 'Journal');
      await workspace.openPage('Reading list.md', 'Reading list');
      await tester.pump(_settle);
      workspace.palette.show();
      await tester.pump(_settle);
      await _shoot(boundary, '$out/palette-groups-$name.png');
      await tester.enterText(find.byType(EditableText).last, 're');
      await tester.pump(_settle);
      await _shoot(boundary, '$out/palette-search-$name.png');
      workspace.palette.hide();
      await tester.pump(_settle);

      await tester.tap(find.text('Middlemarch'));
      await tester.pump(_settle);
      await tester.tap(find.byTooltip('Rows and columns'));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/table-menu-$name.png');
      tester.widget<LineRow>(find.byType(LineRow).first).editor.closePanel();
      await tester.pump(_settle);

      await workspace.openPage('space:team:Plans.md', 'Plans');
      await tester.pump(_settle);
      await _shoot(boundary, '$out/presence-$name.png');
    }
  }, skip: out == null);

  testWidgets('screenshots of quick capture on a phone', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    const ratio = 2.0;
    final backend = FakeBackend();
    tester.view
      ..physicalSize = const Size(390 * ratio, 844 * ratio)
      ..devicePixelRatio = ratio
      ..padding = const FakeViewPadding(top: 24 * ratio, bottom: 16 * ratio)
      ..viewPadding = const FakeViewPadding(top: 24 * ratio, bottom: 16 * ratio);
    addTearDown(tester.view.reset);
    final boundary = GlobalKey();
    await tester.pumpWidget(
      RepaintBoundary(
        key: boundary,
        child: CortexMdApp(start: () async => backend),
      ),
    );
    await tester.pump(_settle);
    final workspace = tester.widget<Shell>(find.byType(Shell)).workspace;

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      final name = theme.name;
      workspace.appearance.setTheme(theme);
      workspace.phoneNav.go(Destination.pages);
      await tester.pump(_settle);
      await tester.tap(find.byType(NewButton));
      await tester.pump(_settle);
      await tester.tap(find.text('Quick capture'));
      await tester.pump(_settle);
      await tester.enterText(
        find.descendant(of: find.byType(CaptureSheet), matching: find.byType(EditableText)),
        'Call the plumber about the kitchen tap',
      );
      await tester.pump(_settle);
      await _shoot(boundary, '$out/capture-$name.png', ratio: ratio);
      // Typed words ask before they go.
      await tester.tap(find.text('Cancel'));
      await tester.pump(_settle);
      await tester.tap(find.text('Discard'));
      await tester.pump(_settle);
    }
    debugDefaultTargetPlatformOverride = null;
  }, skip: out == null);
}
