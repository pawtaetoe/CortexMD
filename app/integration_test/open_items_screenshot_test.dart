// Screenshots of the Phase 8 open items in SHOT_DIR, light then dark, over the test fakes (no
// GitHub token or server here): threads-<theme>.png (margin icons, the panel with Delete on
// one's own comment), ruleset-<theme>.png, board-moved-<theme>.png, display-name-<theme>.png
// and week-long-<theme>.png. Skips when SHOT_DIR is unset (README).
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/settings_part.dart';
import 'package:cortexmd/src/state/issues_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/support/fake_backend.dart';

const _settle = Duration(milliseconds: 600);
const _long = 'Quarterly planning review with the whole design team';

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

Map<String, Object?> _text(String text, [String? thread]) => {
  'type': 'text',
  'text': text,
  if (thread != null)
    'marks': [
      {
        'type': 'reviewHighlight',
        'attrs': {'commentId': thread},
      },
    ],
};

Map<String, Object?> _paragraph(List<Map<String, Object?>> content) => {
  'type': 'paragraph',
  'content': content,
};

// A page with a comment thread and a suggestion, ada's own comment among them.
FakeBackend _backend() {
  final today = todayDay();
  final backend = FakeBackend(paired: true)
    ..serverUrl = 'https://cortex.example.com'
    ..properties['$_long.md'] = {'date': today, 'time': '10:00', 'end_time': '11:30'}
    ..properties['Standup.md'] = {'date': today, 'time': '10:00', 'end_time': '10:30'}
    ..properties['Lunch.md'] = {'date': today, 'time': '10:15', 'end_time': '11:00'};
  backend.pages['local']!.addAll({
    '$_long.md': _long,
    'Standup.md': 'Standup',
    'Lunch.md': 'Lunch',
  });
  backend.bodies['Journal.md'] = jsonEncode({
    'type': 'doc',
    'content': [
      _paragraph([_text('Monday started slow, then the release went out before lunch.')]),
      _paragraph([
        _text('We agreed to '),
        _text('move the review to Thursdays', 'c1'),
        _text(' so the whole team can join.'),
      ]),
      _paragraph([_text('Next: write up the plan and share it with design.')]),
      _paragraph([_text('The new board '), _text('looks much clearer', 'c2'), _text(' now.')]),
    ],
  });
  backend.reviews['Journal.md'] = 'review';
  backend.rights['Journal.md'] = const PageRights(access: EditAccess.edit, startsThreads: true);
  backend.threads['review'] = const [
    ReviewThread(
      id: 'c1',
      title: '“move the review to Thursdays”',
      comments: [
        ThreadComment(
          id: 'm1',
          writer: 'grace',
          text: 'Does Thursday clash with the release train?',
        ),
        ThreadComment(id: 'm2', writer: 'ada', text: 'Not after the 14th; I checked.'),
      ],
      onPage: false,
    ),
    ReviewThread(
      id: 'c2',
      title: '“looks much clearer”',
      change: ProposedChange(old: 'looks much clearer', new_: 'reads more clearly'),
      comments: [ThreadComment(id: 'm3', writer: 'Agent', text: 'Plainer wording.')],
      onPage: false,
    ),
  ];
  return backend;
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final out = Platform.environment['SHOT_DIR'];

  testWidgets('screenshots of threads, a ruleset, a moved card, the name and Week', (tester) async {
    final backend = _backend();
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

      await workspace.openPage('Journal.md', 'Journal');
      await tester.pump(_settle);
      final review = tester.widget<LineRow>(find.byType(LineRow).first).editor.review!;
      review.hovered.value = 'c1';
      await tester.pump(_settle);
      await _shoot(boundary, '$out/thread-margin-$name.png');
      review.hovered.value = null;
      review.show(focus: 'c1');
      await tester.pump(_settle);
      await _shoot(boundary, '$out/threads-$name.png');
      review.close();

      workspace.openAdmin('octo/notes');
      await tester.pump(_settle);
      await tester.tap(find.text('Rulesets'));
      await tester.pump(_settle);
      if (find.text('View rules').evaluate().isNotEmpty) {
        await tester.tap(find.text('View rules').first);
        await tester.pump(_settle);
      }
      await _shoot(boundary, '$out/ruleset-$name.png');

      workspace.openIssues();
      await tester.pump(_settle);
      workspace.issuesOf('local').showMode(IssuesMode.board);
      await tester.pump(_settle);
      final card = find.text('Calendar week view drops all-day events');
      if (find.text('Todo  2').evaluate().isNotEmpty) {
        final to = tester.getCenter(find.text('Done  1')) + const Offset(0, 40);
        await tester.drag(card, to - tester.getCenter(card));
        await tester.pump(_settle);
      }
      await _shoot(boundary, '$out/board-moved-$name.png');
      workspace.issuesOf('local').showMode(IssuesMode.list);
      _clearNotices(workspace);

      workspace.openSettings();
      workspace.settingsPage.value = SettingsPage.account;
      await tester.pump(_settle);
      final account = find.byType(SettingsSection);
      final edit = find.descendant(of: account, matching: find.text('Edit'));
      await tester.ensureVisible(edit);
      await tester.pump(_settle);
      await tester.tap(edit);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/display-name-$name.png');
      await tester.tap(find.descendant(of: account, matching: find.text('Cancel')));
      await tester.pump(_settle);

      workspace.openCalendar();
      await tester.pump(_settle);
      workspace.calendar.setMode(CalendarMode.week);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/week-long-$name.png');
    }
  }, skip: out == null);
}
