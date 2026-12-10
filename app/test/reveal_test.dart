// Show in file manager (docs/03 §4): the page menu's way to the page's file, desktop only,
// through the backend's opener, faked here so nothing opens on the desktop.
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/shell_harness.dart';

Finder _row(String title) => find.descendant(of: find.byType(RowBody), matching: find.text(title));

Future<void> _pageMenuOf(WidgetTester tester, String title) async {
  await tester.tap(_row(title));
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
}

// Opens the page menu's More submenu; on a phone the menu scrolls to it.
Future<void> _moreOf(WidgetTester tester) async {
  await tester.ensureVisible(find.text('More…'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('More…'));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('Show in file manager shows the page’s file, redrawing nothing', (tester) async {
    final backend = await pumpShell(tester);
    await _pageMenuOf(tester, 'Journal');
    await _moreOf(tester);
    final counts = BuildCounts()..start();
    await tester.tap(find.text('Show in file manager'));
    await tester.pumpAndSettle();
    expect(backend.revealed, ['Journal.md']);
    expect(counts.of(RowBody), 0);
    expect(counts.of(EditorView), 0);
  });

  testWidgets('a file manager that won’t open says so', (tester) async {
    final backend = await pumpShell(tester);
    backend.revealFailures.add(
      const BridgeError(code: 'INTERNAL', message: 'Couldn’t open the file manager.'),
    );
    await _pageMenuOf(tester, 'Journal');
    await _moreOf(tester);
    await tester.tap(find.text('Show in file manager'));
    await tester.pumpAndSettle();
    expect(
      find.text('Couldn’t show Journal in the file manager. Couldn’t open the file manager.'),
      findsOneWidget,
    );
  });

  testWidgets('a phone has no file manager entry', (tester) async {
    await pumpShell(tester, size: const Size(390, 844));
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    await _moreOf(tester);
    expect(find.text('Copy file path'), findsOneWidget);
    expect(find.text('Show in file manager'), findsNothing);
  });
}
