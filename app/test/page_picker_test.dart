// The page picker's rows: each is a button the keyboard reaches with Tab and Enter presses,
// while the arrow keys still move the highlight from the search field and a click still picks.
import 'dart:async';

import 'package:cortexmd/src/ui/page/move_picker.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _moved = 'Projects/Native app.md';

// The picker for moving Native app, over a shell with its pages.
Future<FakeBackend> _openPicker(WidgetTester tester) async {
  final backend = await pumpShell(tester);
  unawaited(showMovePicker(tester.element(find.byType(Shell)), shellWorkspace(tester), _moved));
  await tester.pumpAndSettle();
  return backend;
}

Finder _row(String title) => find.bySemanticsLabel('Move inside $title');

void main() {
  testWidgets('Tab from the search field reaches a row and Enter picks it', (tester) async {
    final backend = await _openPicker(tester);
    expect(_row('Top level'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    // The first row is Top level, so the page left Projects.
    expect(backend.pages['local']!['Native app.md'], 'Native app');
    expect(backend.pages['local']!.containsKey(_moved), isFalse);
  });

  testWidgets('the arrow keys move the highlight from the field, and Enter picks that row', (
    tester,
  ) async {
    final backend = await _openPicker(tester);
    expect(tester.getSemantics(_row('Top level')), isSemantics(isSelected: true));

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pump();
    expect(tester.getSemantics(_row('Top level')), isNot(isSemantics(isSelected: true)));

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.pump();
    expect(tester.getSemantics(_row('Top level')), isSemantics(isSelected: true));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(backend.pages['local']!['Native app.md'], 'Native app');
  });

  testWidgets('a click on a row picks it', (tester) async {
    final backend = await _openPicker(tester);
    await tester.tap(find.text('Top level'));
    await tester.pumpAndSettle();
    expect(backend.pages['local']!['Native app.md'], 'Native app');
  });
}
