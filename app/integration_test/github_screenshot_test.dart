// Screenshots of the second 8f slice in SHOT_DIR, light then dark, over the test fakes (no
// GitHub token or server here): issues-board-<theme>.png, admin-<theme>.png (secrets),
// notion-progress-<theme>.png, join-<theme>.png and week-<theme>.png. Skips when SHOT_DIR is
// unset (README).
import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/rust/api/sharing.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/issues_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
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

void _clearNotices(Workspace workspace) {
  for (final notice in workspace.notices.shown.value) {
    workspace.notices.dismiss(notice.id);
  }
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final out = Platform.environment['SHOT_DIR'];

  testWidgets('screenshots of Issues, admin, Notion import, Join and Week', (tester) async {
    final today = todayDay();
    final backend = FakeBackend(paired: true)
      ..serverUrl = 'https://old.example.com'
      ..marks = [
        const SharedMark(path: 'Journal.md', people: 2, links: 0),
        const SharedMark(path: 'Reading list.md', people: 0, links: 1),
      ]
      ..properties['Journal.md'] = {'date': today, 'time': '09:00', 'end_time': '10:30'}
      ..properties['Projects.md'] = {'date': today, 'time': '09:30'}
      ..properties['Reading list.md'] = {'date': addDays(today, 1)};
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
      _clearNotices(workspace);

      workspace.openIssues();
      await tester.pump(_settle);
      workspace.issuesOf('local').showMode(IssuesMode.board);
      await tester.pump(_settle);
      workspace.issuesOf('local').selected.value = 'octo/notes#9';
      await tester.pump(_settle);
      await _shoot(boundary, '$out/issues-board-$name.png');
      workspace.issuesOf('local').selected.value = null;
      workspace.issuesOf('local').showMode(IssuesMode.list);

      workspace.openAdmin('octo/notes');
      await tester.pump(_settle);
      await _shoot(boundary, '$out/admin-$name.png');

      workspace.openCalendar();
      await tester.pump(_settle);
      workspace.calendar.setMode(CalendarMode.week);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/week-$name.png');

      backend.importGate = Completer<void>();
      workspace.pickZip = () async => '/exports/notion.zip';
      final importing = workspace.importFromNotion();
      await tester.pump();
      workspace.notionProgress.value = (120, 340);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/notion-progress-$name.png');
      backend.importGate!.complete();
      await importing;
      await tester.pump(_settle);
      _clearNotices(workspace);

      workspace.offerJoin('cortexmd://join?server=https%3A%2F%2Fcortex.example.com&code=K7QD-M2XP');
      await tester.pump(_settle);
      await _shoot(boundary, '$out/join-$name.png');
      workspace.joinLink.value = null;
      Navigator.of(tester.element(find.byType(Shell))).pop();
      await tester.pump(_settle);
    }
  }, skip: out == null);
}
