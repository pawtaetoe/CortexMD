// Each interaction rebuilds only what it changes (docs/05 §6, render scope).
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

void main() {
  testWidgets('a page switch rebuilds the two marked rows and the active tab', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();

    final counts = BuildCounts()..start();
    await tester.tap(find.text('Reading list'));
    await tester.pumpAndSettle();
    counts.stop();

    expect(find.text('Body of Reading list.'), findsOneWidget);
    expect(counts.of(RowBody), 2);
    expect(counts.of(TabFace), 1);
    expect(counts.of(PageBody), 1);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(SideSection), 0);
    expect(counts.of(TabStrip), 0);
  });

  testWidgets('opening the palette rebuilds neither the sidebar nor the page', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();

    final counts = BuildCounts()..start();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    counts.stop();

    expect(find.byType(CommandPalette), findsOneWidget);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(SideSection), 0);
    expect(counts.of(RowBody), 0);
    expect(counts.of(TabFace), 0);
    expect(counts.of(MainArea), 0);
    expect(counts.of(PageBody), 0);
  });

  testWidgets('moving the palette selection rebuilds the two rows it moves between', (
    tester,
  ) async {
    await pumpShell(tester);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(CommandPalette).last, 'e');
    await tester.pumpAndSettle();
    expect(find.byType(ResultRow).evaluate().length, greaterThan(2));

    final counts = BuildCounts()..start();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pump();
    counts.stop();

    expect(counts.of(ResultRow), 2);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(RowBody), 0);
  });

  testWidgets('unfolding a page rebuilds its section only', (tester) async {
    await pumpShell(tester);
    expect(find.text('Native app'), findsNothing);

    final counts = BuildCounts()..start();
    await tester.tap(find.bySemanticsLabel('Unfold Projects'));
    await tester.pumpAndSettle();
    counts.stop();

    // The section's five rows as they now show, and nothing outside it.
    expect(find.text('Native app'), findsOneWidget);
    expect(counts.of(TreeRowTile), 5);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(SideSection), 0);
    expect(counts.of(TabFace), 0);
    expect(counts.of(MainArea), 0);
  });

  testWidgets('moving a tab rebuilds no tab face, row or page', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    final workspace = shellWorkspace(tester);
    workspace.tabs.open(const PageTarget('Reading list.md', 'Reading list'));
    await tester.pumpAndSettle();

    final counts = BuildCounts()..start();
    workspace.tabs.move(workspace.tabs.tabs.value.last.id, 0);
    await tester.pumpAndSettle();
    counts.stop();

    expect(counts.of(TabFace), 0);
    expect(counts.of(TabChip), 0);
    expect(counts.of(RowBody), 0);
    expect(counts.of(PageBody), 0);
    expect(counts.of(MainArea), 0);
  });

  testWidgets('folding a section rebuilds that section alone', (tester) async {
    // Tall enough that the fold brings no new row into view.
    await pumpShell(tester, backend: FakeBackend(paired: true), size: const Size(1440, 1200));

    final counts = BuildCounts()..start();
    await tester.tap(find.bySemanticsLabel('Fold Synced'));
    await tester.pumpAndSettle();
    counts.stop();

    expect(find.text('Roadmap'), findsNothing);
    // Only the Server section's own listener rebuilds; none of Local's rows.
    expect(counts.of(SideSection), 0);
    expect(counts.of(RowBody), 0);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(TabFace), 0);
    expect(counts.of(MainArea), 0);
  });

  testWidgets('a notice rebuilds nothing but itself', (tester) async {
    await pumpShell(tester);
    final workspace = shellWorkspace(tester);

    final counts = BuildCounts()..start();
    workspace.notices.say('Moved Journal inside Projects.');
    await tester.pumpAndSettle();
    counts.stop();

    expect(find.text('Moved Journal inside Projects.'), findsOneWidget);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(RowBody), 0);
    expect(counts.of(TabFace), 0);
    expect(counts.of(MainArea), 0);
    await tester.pump(const Duration(seconds: 6));
  });
}
