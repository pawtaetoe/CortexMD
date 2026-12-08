// Screenshots of the 8f views in SHOT_DIR, light then dark: calendar-<theme>.png (Month),
// table-<theme>.png and kanban-<theme>.png over a generated vault in the real app-core, and
// share-<theme>.png over the test FakeBackend, as the real app here has no server, and
// tasks-list/board/empty-<theme>.png and settings-advanced-closed/open-<theme>.png over it
// too. Skips when SHOT_DIR is unset (README).
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/rust/api/sharing.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/state/tasks_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/share/share_dialog.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/support/fake_backend.dart';
import 'support/bench_vault.dart';
import 'support/real_app.dart';

const _settle = Duration(milliseconds: 600);

Future<void> _shoot(GlobalKey boundary, String path) async {
  final render = boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final image = await render.toImage();
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  File(path).writeAsBytesSync(png!.buffer.asUint8List());
}

void _clearNotices(Workspace workspace) {
  for (final notice in workspace.notices.shown.value) {
    workspace.notices.dismiss(notice.id);
  }
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final out = Platform.environment['SHOT_DIR'];

  testWidgets('screenshots of the calendar, Table and Kanban', (tester) async {
    final home = throwawayHome();
    writeViewPages(Directory('${home.path}/CortexMD'), todayDay(), events: 40, rows: 14);
    final boundary = GlobalKey();
    final workspace = await startRealApp(tester, home, boundary: boundary);
    const board = 'Board.md';

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      final name = theme.name;
      workspace.appearance.setTheme(theme);
      _clearNotices(workspace);

      workspace.openCalendar();
      await tester.pump(_settle);
      await _shoot(boundary, '$out/calendar-$name.png');

      await workspace.openPage(board, 'Board');
      workspace.views.set(board, PageMode.table);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/table-$name.png');

      workspace.views.set(board, PageMode.kanban);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/kanban-$name.png');
      workspace.views.set(board, PageMode.document);
    }
  }, skip: out == null);

  testWidgets('screenshots of the Share dialog', (tester) async {
    const page = 'server:Team notes.md';
    final backend = FakeBackend(paired: true);
    backend.shares[page] = [
      const DirectAccess(
        user: 'grace',
        name: 'Grace Hopper',
        email: 'grace@example.com',
        level: 'edit',
        guest: false,
      ),
      const DirectAccess(
        user: 'bo',
        name: 'Bo Lindqvist',
        email: 'bo@example.org',
        level: 'comment',
        guest: true,
      ),
    ];
    await backend.createLink(page, const NewLink(level: 'read', scope: 'anyone'));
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

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      workspace.appearance.setTheme(theme);
      await workspace.openPage(page, 'Team notes');
      await tester.pump(_settle);
      final shell = tester.element(find.byType(Shell));
      showShareDialog(shell, workspace, page);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/share-${theme.name}.png');
      Navigator.of(shell).pop();
      await tester.pump(_settle);
    }
  }, skip: out == null);

  testWidgets('screenshots of Tasks and Settings → Advanced', (tester) async {
    final backend = FakeBackend()..taskItems.addAll(sampleTasks());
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
    final tasks = workspace.tasks;
    final all = [...backend.taskItems];

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      final name = theme.name;
      workspace.appearance.setTheme(theme);
      backend.taskItems
        ..clear()
        ..addAll(all);
      workspace.openTasks();
      tasks.showLayout(TasksLayout.list);
      await tasks.reload();
      await tester.pump(_settle);
      await _shoot(boundary, '$out/tasks-list-$name.png');

      tasks.showLayout(TasksLayout.board);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/tasks-board-$name.png');

      backend.taskItems.clear();
      tasks.showLayout(TasksLayout.list);
      await tasks.reload();
      await tester.pump(_settle);
      await _shoot(boundary, '$out/tasks-empty-$name.png');

      workspace.openSettings();
      await tester.pump(_settle);
      final advanced = find.text('Advanced');
      await tester.scrollUntilVisible(
        advanced,
        300,
        scrollable: find
            .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
            .first,
      );
      await tester.ensureVisible(advanced);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/settings-advanced-closed-$name.png');
      await tester.tap(advanced);
      await tester.pump(_settle);
      await tester.ensureVisible(find.text('Open issues'));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/settings-advanced-open-$name.png');
      await tester.tap(advanced);
      await tester.pump(_settle);
    }
  }, skip: out == null);
}
