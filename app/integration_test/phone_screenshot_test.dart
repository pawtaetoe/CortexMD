// Screenshots of the phone layout in SHOT_DIR, light then dark, at 390×844 with a status
// bar and gesture bar: phone-{pages,page,drawer,search,calendar,tasks-list,tasks-board,
// tasks-empty,settings,settings-advanced,keyboard,dialog,share}-<theme>.png, over the test
// FakeBackend with Android's look. Skips when SHOT_DIR is unset (README).
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/core/incoming_shares.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/phone_nav.dart';
import 'package:cortexmd/src/state/tasks_state.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/calendar/new_event_dialog.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/share_sheet.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/support/fake_backend.dart';

const _settle = Duration(milliseconds: 600);
const _ratio = 2.0;

Future<void> _shoot(GlobalKey boundary, String path) async {
  final render = boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final image = await render.toImage(pixelRatio: _ratio);
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  File(path).writeAsBytesSync(png!.buffer.asUint8List());
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final out = Platform.environment['SHOT_DIR'];

  testWidgets('screenshots of the phone layout', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    final backend = FakeBackend(
      bodies: {
        'Journal.md': docJson([
          'Walked to the market before work; the light on the river was worth the early start.',
          'Ideas for the weekend: finish the bookshelf, call Mum, and plan the garden beds.',
          'Reading Middlemarch again. Dorothea makes more sense the second time.',
        ]),
      },
    );
    tester.view
      ..physicalSize = const Size(390 * _ratio, 844 * _ratio)
      ..devicePixelRatio = _ratio
      ..padding = const FakeViewPadding(top: 24 * _ratio, bottom: 16 * _ratio)
      ..viewPadding = const FakeViewPadding(top: 24 * _ratio, bottom: 16 * _ratio);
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
    final nav = workspace.phoneNav;

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      final name = theme.name;
      workspace.appearance.setTheme(theme);
      nav.go(Destination.pages);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-pages-$name.png');

      await workspace.openPage('Journal.md', 'Journal');
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-page-$name.png');

      await tester.tap(find.byTooltip('Pages'));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-drawer-$name.png');
      Navigator.of(tester.element(find.byType(Drawer))).pop();
      await tester.pump(_settle);

      nav.go(Destination.search);
      await tester.pump(_settle);
      await tester.enterText(find.byType(EditableText).last, 'pro');
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-search-$name.png');
      workspace.palette.hide();
      await tester.pump(_settle);

      nav.go(Destination.calendar);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-calendar-$name.png');

      backend.taskItems
        ..clear()
        ..addAll(sampleTasks());
      nav.go(Destination.tasks);
      workspace.tasks.showLayout(TasksLayout.list);
      await workspace.tasks.reload();
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-tasks-list-$name.png');
      workspace.tasks.showLayout(TasksLayout.board);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-tasks-board-$name.png');
      backend.taskItems.clear();
      workspace.tasks.showLayout(TasksLayout.list);
      await workspace.tasks.reload();
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-tasks-empty-$name.png');

      nav.go(Destination.settings);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-settings-$name.png');
      final settings = find
          .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
          .first;
      await tester.scrollUntilVisible(find.text('Advanced'), 300, scrollable: settings);
      await tester.ensureVisible(find.text('Advanced'));
      await tester.pump(_settle);
      await tester.tap(find.text('Advanced'));
      await tester.pump(_settle);
      await tester.scrollUntilVisible(find.text('Repositories'), 300, scrollable: settings);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-settings-advanced-$name.png');
      await tester.ensureVisible(find.text('Advanced'));
      await tester.pump(_settle);
      await tester.tap(find.text('Advanced'));
      await tester.pump(_settle);
      nav.go(Destination.calendar);
      await tester.pump(_settle);

      final shell = tester.element(find.byType(Shell));
      showNewEvent(shell, day: '2026-12-09', calendar: workspace.calendar, workspace: workspace);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-dialog-$name.png');
      Navigator.of(shell).pop();
      await tester.pump(_settle);

      // Typing on the page: the keyboard takes the lower part of the screen.
      nav.go(Destination.pages);
      await tester.pump(_settle);
      await tester.tap(find.byType(LineRow).at(1));
      tester.view.viewInsets = const FakeViewPadding(bottom: 300 * _ratio);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-keyboard-$name.png');
      FocusManager.instance.primaryFocus?.unfocus();
      tester.view.resetViewInsets();
      await tester.pump(_settle);

      showShareSheet(
        shell,
        workspace,
        const IncomingShare(
          text: 'How to build a raised garden bed https://example.com/garden-beds',
        ),
      );
      await tester.pump(_settle);
      await _shoot(boundary, '$out/phone-share-$name.png');
      Navigator.of(shell).pop();
      await tester.pump(_settle);
    }
    debugDefaultTargetPlatformOverride = null;
  }, skip: out == null);
}
