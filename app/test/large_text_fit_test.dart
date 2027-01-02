// Words and choices that outgrow a low or narrow screen at larger text sizes scroll or wrap
// rather than being cut.
import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/rust/api/tasks.dart';
import 'package:cortexmd/src/state/issues_state.dart';
import 'package:cortexmd/src/state/sidebar_state.dart';
import 'package:cortexmd/src/state/tasks_state.dart';
import 'package:cortexmd/src/ui/kit/choice_strip.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

class _NoTasks extends FakeBackend {
  @override
  Future<TaskList> listTasks(TaskFilter filter) async => throw Exception('The disk is full.');
}

void _scale(WidgetTester tester, double scale) {
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
}

void main() {
  final android = TargetPlatformVariant.only(TargetPlatform.android);

  testWidgets('a strip’s choices wrap where they don’t fit in a line', (tester) async {
    _scale(tester, 2);
    await pumpShell(tester, size: const Size(360, 780));
    final chosen = <String>[];
    showDialog<void>(
      context: tester.element(find.byType(Scaffold).first),
      builder: (_) => Material(
        child: Center(
          child: SizedBox(
            width: 220,
            child: ChoiceStrip<String>(
              label: 'Theme',
              values: const ['System', 'Light', 'Dark'],
              nameOf: (each) => each,
              chosen: 'System',
              onChosen: chosen.add,
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Dark').hitTestable());
    expect(chosen, ['Dark']);
  }, variant: android);

  // The test font is wider than Figtree, so the strips stack sooner here than in the app.
  for (final (width, scale, beside) in [
    (320.0, 1.0, false),
    (600.0, 1.0, true),
    (390.0, 2.0, false),
  ]) {
    testWidgets('the strips reach both margins at $width wide, text x$scale', (tester) async {
      _scale(tester, scale);
      await pumpShell(tester, size: Size(width, 800));
      final workspace = shellWorkspace(tester)..openTasks();
      await tester.pumpAndSettle();
      final layout = tester.getRect(find.byType(ChoiceStrip<TasksLayout>));
      final status = tester.getRect(find.byType(ChoiceStrip<TaskStatusChoice>));
      expect(layout.left, Space.lg);
      expect(status.right, moreOrLessEquals(width - Space.lg));
      expect(layout.top == status.top, beside);

      workspace.openCalendar();
      await tester.pumpAndSettle();
      final modes = tester.getRect(find.byType(ChoiceStrip<CalendarMode>));
      expect(modes.left, Space.lg);
      expect(modes.right, moreOrLessEquals(width - Space.lg, epsilon: 0.1));

      // Board hides which issues, and leaves List and Board where they were.
      workspace.openIssues('local', false);
      await tester.pumpAndSettle();
      final show = find.byType(ChoiceStrip<IssuesMode>);
      final shown = tester.getRect(show);
      final which = tester.getRect(find.byType(ChoiceStrip<String>));
      expect(shown.right, moreOrLessEquals(width - Space.lg, epsilon: 0.1));
      expect(which.right, moreOrLessEquals(width - Space.lg, epsilon: 0.1));
      expect(which.top, greaterThanOrEqualTo(shown.bottom));
      await tester.tap(find.descendant(of: show, matching: find.text('Board')));
      await tester.pumpAndSettle();
      expect(find.byType(ChoiceStrip<String>), findsNothing);
      expect(tester.getRect(show), shown);
      expect(tester.takeException(), isNull);
    }, variant: android);
  }

  testWidgets('tasks that can’t be read say so with Try again in reach, sideways', (tester) async {
    await pumpShell(tester, backend: _NoTasks(), size: const Size(740, 360));
    shellWorkspace(tester).openTasks();
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(find.text('Try again').hitTestable(), findsOneWidget);
  }, variant: android);

  testWidgets('a page list that failed keeps Try again in reach, sideways', (tester) async {
    await pumpShell(tester, size: const Size(800, 360));
    shellWorkspace(tester).sidebar
      ..failure = 'The server took too long to answer. Check the connection.'
      ..status.value = TreesStatus.failed;
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(find.text('Try again').hitTestable(), findsOneWidget);
  }, variant: android);
}
