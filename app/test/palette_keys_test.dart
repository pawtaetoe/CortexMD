// The palette's arrow keys keep the selected row in view as they walk past the rows shown.
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'shell_test.dart' show openPalette;
import 'support/shell_harness.dart';

Finder _inPalette(Finder finder) =>
    find.descendant(of: find.byType(CommandPalette), matching: finder);

// Opens Journal first, so the palette lists more rows than it shows.
Future<int> _openLongPalette(WidgetTester tester) async {
  await pumpShell(tester);
  await tester.tap(find.descendant(of: find.byType(Sidebar), matching: find.text('Journal')));
  await tester.pumpAndSettle();
  await openPalette(tester);
  final count = shellWorkspace(tester).palette.results.value.items.length;
  expect(count, greaterThan(12));
  return count;
}

Future<void> _arrow(WidgetTester tester, LogicalKeyboardKey key, [int times = 1]) async {
  for (var i = 0; i < times; i++) {
    await tester.sendKeyEvent(key);
    await tester.pump();
  }
  await tester.pumpAndSettle();
}

// The selected row lies whole inside the list.
void _expectSelectedShown(WidgetTester tester) {
  final selected = _inPalette(
    find.byWidgetPredicate((widget) => widget is ResultRow && widget.selected),
  );
  expect(selected, findsOneWidget);
  final list = tester.getRect(_inPalette(find.byType(ListView)));
  final row = tester.getRect(selected);
  expect(row.top, greaterThanOrEqualTo(list.top));
  expect(row.bottom, lessThanOrEqualTo(list.bottom));
}

double _listOffset(WidgetTester tester) => tester
    .state<ScrollableState>(
      find.descendant(of: _inPalette(find.byType(ListView)), matching: find.byType(Scrollable)),
    )
    .position
    .pixels;

void main() {
  testWidgets('arrowing past the shown rows scrolls the selected one into view', (tester) async {
    await _openLongPalette(tester);
    await _arrow(tester, LogicalKeyboardKey.arrowDown, 10);
    expect(shellWorkspace(tester).palette.selected.value, 10);
    _expectSelectedShown(tester);

    // Back at the top, the list is back at its start, heading and all.
    await _arrow(tester, LogicalKeyboardKey.arrowUp, 10);
    expect(shellWorkspace(tester).palette.selected.value, 0);
    _expectSelectedShown(tester);
    expect(_listOffset(tester), 0);
  });

  testWidgets('Up from the top shows the last row', (tester) async {
    final count = await _openLongPalette(tester);
    await _arrow(tester, LogicalKeyboardKey.arrowUp);
    expect(shellWorkspace(tester).palette.selected.value, count - 1);
    _expectSelectedShown(tester);
  });

  testWidgets('the arrows say the row they move to and its place; typing says nothing', (
    tester,
  ) async {
    final count = await _openLongPalette(tester);
    final items = shellWorkspace(tester).palette.results.value.items;
    tester.takeAnnouncements();

    await _arrow(tester, LogicalKeyboardKey.arrowDown, 2);
    await _arrow(tester, LogicalKeyboardKey.arrowUp);
    expect(tester.takeAnnouncements().map((said) => said.message), [
      '${items[1].name}, 2 of $count',
      '${items[2].name}, 3 of $count',
      '${items[1].name}, 2 of $count',
    ]);

    await tester.enterText(_inPalette(find.byType(TextField)), 'read');
    await tester.pumpAndSettle();
    expect(tester.takeAnnouncements(), isEmpty);
  });
}
