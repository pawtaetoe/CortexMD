// Screenshots of the 8f views in SHOT_DIR, light then dark: calendar-<theme>.png (Month),
// table-<theme>.png and kanban-<theme>.png over a generated vault in the real app-core, and
// views-gallery/list/filter-<theme>.png (saved views over a reading list), and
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

// A painted cover in two tones, as a PNG.
Future<List<int>> _cover(ui.Color top, ui.Color bottom) async {
  final recorder = ui.PictureRecorder();
  const size = ui.Size(480, 270);
  ui.Canvas(recorder).drawRect(
    ui.Offset.zero & size,
    ui.Paint()
      ..shader = ui.Gradient.linear(ui.Offset.zero, ui.Offset(0, size.height), [top, bottom]),
  );
  final image = await recorder.endRecording().toImage(480, 270);
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  return png!.buffer.asUint8List();
}

// A reading list of eight books, some with a cover, each related to a Board item, and its
// saved views beside it.
Future<void> _writeShelf(Directory vault) async {
  const books = [
    ('The Left Hand of Darkness', 'active', 'Item 0', true),
    ('A Pattern Language', 'review', 'Item 1', true),
    ('Thinking in Systems', 'backlog', 'Item 2', false),
    ('The Dispossessed', 'done', 'Item 3', true),
    ('How Buildings Learn', 'backlog', 'Item 4', false),
    ('Seeing Like a State', 'active', 'Item 5', false),
    ('The Mushroom at the End of the World', 'done', 'Item 0', true),
    ('Design for the Real World', 'review', 'Item 1', false),
  ];
  const tones = [
    (ui.Color(0xFF6E8B74), ui.Color(0xFF2F3E34)),
    (ui.Color(0xFFC9A26B), ui.Color(0xFF7A5230)),
    (ui.Color(0xFF7C8DB5), ui.Color(0xFF2E3A59)),
    (ui.Color(0xFFB57C7C), ui.Color(0xFF5A2E2E)),
  ];
  Directory('${vault.path}/.attachments').createSync(recursive: true);
  File('${vault.path}/Shelf.md').writeAsStringSync('---\ntitle: Reading list\n---\n');
  for (final (index, (title, status, item, covered)) in books.indexed) {
    var body =
        'Notes on $title: what it argues, the passages worth keeping, and where it '
        'connects to the rest of the shelf.';
    if (covered) {
      final (top, bottom) = tones[index % tones.length];
      File('${vault.path}/.attachments/cover-$index.png')
          .writeAsBytesSync(await _cover(top, bottom));
      body = '![[cover-$index.png]]\n\n$body';
    }
    File('${vault.path}/Shelf/Book $index.md')
      ..parent.createSync(recursive: true)
      ..writeAsStringSync(
        '---\ntitle: $title\nstatus: $status\ndate: 2026-1${index % 2}-0${index + 1}\n'
        'owner: "[[Board/$item]]"\n---\n\n$body\n',
      );
  }
  File('${vault.path}/Shelf.views.yaml').writeAsStringSync('''
views:
- name: Covers
  layout: gallery
  show: [status, owner]
- name: By status
  layout: list
  group: status
  filter:
  - property: status
    is not: done
  - property: date
    after: 2026-10-01
  sort:
  - date
  show: [owner, date]
''');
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

  testWidgets('screenshots of saved views: Gallery, List and the filter editor', (tester) async {
    final home = throwawayHome();
    final vault = Directory('${home.path}/CortexMD');
    writeViewPages(vault, todayDay(), events: 4, rows: 6, shelf: 0, tasks: 0);
    await _writeShelf(vault);
    final boundary = GlobalKey();
    final workspace = await startRealApp(tester, home, boundary: boundary);
    const shelf = 'Shelf.md';

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      final name = theme.name;
      workspace.appearance.setTheme(theme);
      _clearNotices(workspace);
      await workspace.openPage(shelf, 'Reading list');
      workspace.views.set(shelf, PageMode.gallery);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/views-gallery-$name.png');

      await tester.tap(find.bySemanticsLabel('Open the view By status'));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/views-list-$name.png');

      await tester.tap(find.text('Filter (2)'));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/views-filter-$name.png');
      await tester.tap(find.bySemanticsLabel('Close').last);
      await tester.pump(_settle);
      workspace.views.set(shelf, PageMode.document);
      await tester.pump(_settle);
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
      await tester.ensureVisible(find.text('Link a repository…'));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/settings-advanced-open-$name.png');
      await tester.tap(advanced);
      await tester.pump(_settle);
    }
  }, skip: out == null);
}
