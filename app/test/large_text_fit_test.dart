// Words and choices that outgrow a low or narrow screen at larger text sizes scroll or wrap
// rather than being cut.
import 'package:cortexmd/src/rust/api/tasks.dart';
import 'package:cortexmd/src/state/sidebar_state.dart';
import 'package:cortexmd/src/ui/kit/choice_strip.dart';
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
