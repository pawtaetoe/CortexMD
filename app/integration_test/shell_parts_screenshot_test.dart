// Screenshots of the page header's breadcrumbs, the page menu's width and text size strips
// and a full tab strip with its list open, in SHOT_DIR, light then dark, over the test
// fakes: breadcrumbs-<theme>.png, page-menu-look-<theme>.png and tab-overflow-<theme>.png;
// then pinned-<theme>.png, new-tab-<theme>.png and sync-<look>-<theme>.png.
// Skips when SHOT_DIR is unset (README).
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/rust/api/settings.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/sync_mark.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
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

  testWidgets('screenshots of the Pinned section, the New tab and the sync mark', (tester) async {
    final backend = FakeBackend(paired: true)
      ..sync = SyncStatus(
        reach: SyncReach.online,
        state: SyncState.idle,
        lastSynced: DateTime(2026, 12, 9, 10, 30).millisecondsSinceEpoch ~/ 1000,
      );
    backend.device.write('pins:/vault', ['Journal.md', 'server:Roadmap.md', 'Projects.md']);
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
    for (final (path, title) in [
      ('Reading list.md', 'Reading list'),
      ('server:Team notes.md', 'Team notes'),
      ('Projects/Native app.md', 'Native app'),
      ('Journal.md', 'Journal'),
    ]) {
      await workspace.openPage(path, title);
      await tester.pump(_settle);
    }

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      final name = theme.name;
      workspace.appearance.setTheme(theme);
      await tester.pump(_settle);
      // Opening pages scrolled the tree; show it from the top, rows uncut.
      // The search box scrolls sideways; the tree is the one that scrolls down.
      final tree = find.descendant(
        of: find.byType(Sidebar),
        matching: find.byWidgetPredicate(
          (w) => w is Scrollable && w.axisDirection == AxisDirection.down,
        ),
      );
      for (final list in tester.stateList<ScrollableState>(tree)) {
        list.position.jumpTo(0);
      }
      await tester.pump(_settle);
      await _shootPart(
        boundary,
        const Rect.fromLTWH(0, 0, Space.sidebarUsual, 460),
        '$out/pinned-$name.png',
      );

      workspace.tabs.open(const NewTabTarget());
      await tester.pump(_settle);
      await _shoot(boundary, '$out/new-tab-$name.png');
      workspace.tabs.close(workspace.tabs.tabs.value.last.id);
      await tester.pump(_settle);

      final heading = tester.getRect(find.byType(SyncMark)).inflate(4);
      final strip = Rect.fromLTRB(0, heading.top, Space.sidebarUsual, heading.bottom);
      for (final (look, status) in [
        ('synced', backend.sync),
        ('syncing', const SyncStatus(reach: SyncReach.online, state: SyncState.syncing)),
        ('offline', const SyncStatus(reach: SyncReach.offline, state: SyncState.idle)),
        ('attention', const SyncStatus(reach: SyncReach.refused, state: SyncState.idle)),
      ]) {
        workspace.sync.heard(
          jsonEncode({
            'reach': status.reach?.name,
            'state': status.state.name,
            'lastSynced': status.lastSynced,
          }),
        );
        await tester.pump(_settle);
        await _shootPart(boundary, strip, '$out/sync-$look-$name.png');
      }
      // Its tooltip, on hover.
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: tester.getCenter(find.byType(SyncFace)));
      await tester.pump(const Duration(seconds: 2));
      await _shootPart(
        boundary,
        Rect.fromLTRB(0, heading.top - 8, 520, heading.bottom + 60),
        '$out/sync-tooltip-$name.png',
      );
      await mouse.removePointer();
      await tester.pump(_settle);
    }
  }, skip: out == null);
}

// The part `rect` of the window, at twice its size so a small mark reads.
Future<void> _shootPart(GlobalKey boundary, Rect rect, String path) async {
  final render = boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final whole = await render.toImage(pixelRatio: 2);
  final recorder = ui.PictureRecorder();
  final size = rect.size * 2;
  Canvas(recorder).drawImageRect(
    whole,
    Rect.fromLTWH(rect.left * 2, rect.top * 2, size.width, size.height),
    Offset.zero & size,
    Paint(),
  );
  final part = await recorder.endRecording().toImage(size.width.round(), size.height.round());
  final png = await part.toByteData(format: ui.ImageByteFormat.png);
  File(path).writeAsBytesSync(png!.buffer.asUint8List());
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
