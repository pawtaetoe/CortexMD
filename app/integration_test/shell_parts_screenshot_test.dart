// Screenshots of the page header's breadcrumbs, the page menu's width and text size strips
// and a full tab strip with its list open, in SHOT_DIR, light then dark, over the test
// fakes: breadcrumbs-<theme>.png, page-menu-look-<theme>.png and tab-overflow-<theme>.png.
// Skips when SHOT_DIR is unset (README).
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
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

// Closes the open menu by its route, as a click outside it would.
Future<void> _escape(WidgetTester tester) async {
  await tester.binding.handlePopRoute();
  await tester.pump(_settle);
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final out = Platform.environment['SHOT_DIR'];

  testWidgets('screenshots of breadcrumbs, the page menu\'s strips and many tabs', (tester) async {
    final backend = FakeBackend(paired: true);
    backend.pages['server']!.addAll({
      'server:Garden.md': 'Garden',
      'server:Garden/Vegetable beds.md': 'Vegetable beds',
      'server:Garden/Vegetable beds/North side.md': 'North side',
      'server:Garden/Vegetable beds/North side/Tomatoes.md': 'Tomatoes',
      'server:Garden/Vegetable beds/North side/Tomatoes/Watering.md': 'Watering',
      'server:Garden/Vegetable beds/North side/Tomatoes/Staking.md': 'Staking',
      for (final title in _tabTitles) 'server:$title.md': title,
    });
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

      await workspace.openPage(
        'server:Garden/Vegetable beds/North side/Tomatoes/Watering.md',
        'Watering',
      );
      await tester.pump(_settle);
      await tester.tap(find.bySemanticsLabel('Show pages next to Watering'));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/breadcrumbs-$name.png');
      await _escape(tester);

      await tester.tap(find.bySemanticsLabel('Page menu'));
      await tester.pump(_settle);
      await tester.tap(find.bySemanticsLabel('Large text').last);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/page-menu-look-$name.png');
      await tester.tap(find.bySemanticsLabel('Medium text').last);
      await _escape(tester);

      final tabs = workspace.tabs;
      final opened = tabs.tabs.value.length;
      for (final (at, title) in _tabTitles.indexed) {
        tabs.open(PageTarget('server:$title.md', title), at: opened + at);
      }
      tabs.select(tabs.tabs.value[8].id);
      await tester.pump(_settle);
      await tester.tap(find.bySemanticsLabel('All open tabs'));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/tab-overflow-$name.png');
      await _escape(tester);
      for (final tab in [...tabs.tabs.value.skip(1)]) {
        tabs.close(tab.id);
      }
      await tester.pump(_settle);
      expect(find.byType(TabStrip), findsOneWidget);
    }
  }, skip: out == null);
}

const _tabTitles = [
  'Roadmap',
  'Team notes',
  'Garden',
  'Weekly review',
  'Reading list',
  'Recipes',
  'Trip to Lisbon',
  'Budget 2027',
  'Book club',
  'Home repairs',
  'Ideas',
  'Meeting notes',
  'Running plan',
  'Gift ideas',
];
