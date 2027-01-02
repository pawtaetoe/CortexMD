// A table's rows and columns with a mouse: bars as long as the line they stand for, which open
// its menu and drag to move it, a right-click on a cell, and what stays as it was on touch.
import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/table_ops.dart';
import 'package:cortexmd/src/editor/widgets/floating_menu.dart';
import 'package:cortexmd/src/editor/widgets/table_block.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

Map<String, Object?> _table() => node('table', [
  for (final (kind, cells) in [
    ('tableHeader', ['A', 'B', 'C']),
    ('tableCell', ['1', '2', '3']),
    ('tableCell', ['4', '5', '6']),
  ])
    node('tableRow', [
      for (final cell in cells) node(kind, [p(cell)]),
    ]),
]);

Map<String, Object?> _tableIn(EditorController editor) =>
    ((bodyOf(editor)['content'] as List).firstWhere(
      (node) => (node as Map)['type'] == 'table',
    ) as Map).cast<String, Object?>();

List<String> _grid(Map<String, Object?> table) => [
  for (var row = 0; row < rowCount(table); row++)
    [
      for (var column = 0; column < columnCount(table); column++)
        ((cellContent(table, row, column)?.firstOrNull as Map?)?['text'] as String?) ?? '',
    ].join(' '),
];

Finder _bar(String label) => find.bySemanticsLabel('$label menu');

Finder _entry(String label) =>
    find.descendant(of: find.byType(KeyboardMenu), matching: find.text(label));

double _shown(WidgetTester tester, String label) => tester
    .widget<AnimatedOpacity>(
      find.descendant(of: _bar(label), matching: find.byType(AnimatedOpacity)),
    )
    .opacity;

Future<TestGesture> _mouse(WidgetTester tester, Offset at) async {
  final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
  await mouse.addPointer(location: at);
  addTearDown(mouse.removePointer);
  await tester.pumpAndSettle();
  return mouse;
}

// Drags bar `label` by mouse to `to`, in steps as a hand does.
Future<void> _drag(WidgetTester tester, String label, Offset to) async {
  final from = tester.getCenter(_bar(label));
  final mouse = await tester.startGesture(from, kind: PointerDeviceKind.mouse);
  for (var step = 1; step <= 4; step++) {
    await mouse.moveTo(Offset.lerp(from, to, step / 4)!);
    await tester.pump();
  }
  await mouse.up();
  await tester.pumpAndSettle();
}

void main() {
  group('moving a line', () {
    test('a row goes to its new place, the others closing up', () {
      expect(_grid(moveRow(_table(), 1, 2)), ['A B C', '4 5 6', '1 2 3']);
      expect(_grid(moveRow(_table(), 2, 1)), ['A B C', '4 5 6', '1 2 3']);
    });

    test('a column takes its header and its width with it', () {
      final moved = moveColumn(setColumnWidth(_table(), 0, 120), 0, 2);
      expect(_grid(moved), ['B C A', '2 3 1', '5 6 4']);
      expect(columnWidths(moved), [null, null, 120]);
      expect(isHeader(moved, 0, 2), isTrue);
    });

    test('a row short of cells is filled out, so its columns still line up', () {
      final short = node('table', [
        node('tableRow', [
          for (final words in ['A', 'B']) node('tableHeader', [p(words)]),
        ]),
        node('tableRow', [
          node('tableCell', [p('1')]),
        ]),
      ]);
      expect(_grid(moveColumn(short, 1, 0)), ['B A', ' 1']);
    });

    test('the header row stays first, and nothing goes past an end', () {
      expect(canMoveRow(_table(), 0, 1), isFalse);
      expect(canMoveRow(_table(), 1, 0), isFalse);
      expect(canMoveRow(_table(), 1, 2), isTrue);
      expect(canMoveRow(_table(), 2, 3), isFalse);
      expect(canMoveColumn(_table(), -1), isFalse);
      expect(canMoveColumn(_table(), 0), isTrue);
      expect(canMoveColumn(_table(), 2), isTrue);
      expect(canMoveColumn(_table(), 3), isFalse);
    });
  });

  group('the bars', () {
    testDesktop('are as long as their row and column', (tester) async {
      await openPage(tester, doc([_table()]));
      final table = tester.getRect(find.byType(Table));
      expect(tester.getSize(_bar('Column 1')).width, closeTo((table.width - tableLane) / 3, 0.1));
      expect(tester.getSize(_bar('Column 1')).height, tableLane);
      expect(tester.getSize(_bar('Row 2')).height, closeTo((table.height - tableLane) / 3, 0.1));
      expect(tester.getSize(_bar('Row 2')).width, tableLane);
    });

    testDesktop('leave the table’s edge in line with the text', (tester) async {
      await openPage(tester, doc([p('before'), _table()]));
      final text = tester.getRect(find.byType(EditableText).last).left;
      expect(tester.getRect(find.byType(Table)).left + tableLane, closeTo(text, 0.5));
    });

    testDesktop('show for the cell under the pointer alone', (tester) async {
      await openPage(tester, doc([_table()]));
      expect(_shown(tester, 'Column 2'), 0);
      final mouse = await _mouse(tester, tester.getCenter(find.text('5')));
      expect(_shown(tester, 'Column 2'), 1);
      expect(_shown(tester, 'Row 3'), 1);
      expect(_shown(tester, 'Column 1'), 0);
      expect(_shown(tester, 'Row 2'), 0);
      await mouse.moveTo(Offset.zero);
      await tester.pumpAndSettle();
      expect(_shown(tester, 'Column 2'), 0);
    });

    testDesktop('show for the cell being typed in', (tester) async {
      await openPage(tester, doc([_table()]));
      await tester.tap(find.text('5'));
      await tester.pumpAndSettle();
      expect(_shown(tester, 'Column 2'), 1);
      expect(_shown(tester, 'Row 3'), 1);
      expect(find.byTooltip('Rows and columns'), findsNothing);
    });

    testDesktop('a click anywhere along one opens that line’s menu alone', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      final bar = tester.getRect(_bar('Column 2'));
      await tester.tapAt(bar.topLeft + const Offset(4, 2), kind: PointerDeviceKind.mouse);
      await tester.pumpAndSettle();
      expect(_entry('Insert column left'), findsOneWidget);
      expect(_entry('Insert row below'), findsNothing);
      await tester.tap(_entry('Delete column'));
      await tester.pumpAndSettle();
      expect(_grid(_tableIn(editor)), ['A C', '1 3', '4 6']);
    });

    testDesktop('a column drags past another, and back to its place', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      await _drag(tester, 'Column 1', tester.getRect(_bar('Column 3')).centerRight);
      expect(_grid(_tableIn(editor)), ['B C A', '2 3 1', '5 6 4']);
      await _drag(tester, 'Column 3', tester.getRect(_bar('Column 1')).centerLeft);
      expect(_grid(_tableIn(editor)), ['A B C', '1 2 3', '4 5 6']);
      expect(find.byType(KeyboardMenu), findsNothing);
    });

    testDesktop('a row drags, but never above the header', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      await _drag(tester, 'Row 3', tester.getRect(find.byType(Table)).topLeft);
      expect(_grid(_tableIn(editor)), ['A B C', '4 5 6', '1 2 3']);
    });

    testDesktop('the header row doesn’t drag', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      await _drag(tester, 'Row 1', tester.getRect(_bar('Row 3')).bottomCenter);
      expect(_grid(_tableIn(editor)), ['A B C', '1 2 3', '4 5 6']);
    });

    testDesktop('a move is undone in one step', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      await _drag(tester, 'Column 1', tester.getRect(_bar('Column 3')).centerRight);
      editor.undo();
      await tester.pumpAndSettle();
      expect(_grid(_tableIn(editor)), ['A B C', '1 2 3', '4 5 6']);
    });

    testDesktop('moving the pointer over cells never rebuilds the table', (tester) async {
      await openPage(tester, doc([_table()]));
      final mouse = await _mouse(tester, tester.getCenter(find.text('1')));
      final counts = BuildCounts()..start();
      await mouse.moveTo(tester.getCenter(find.text('5')));
      await tester.pump();
      await mouse.moveTo(tester.getCenter(_bar('Column 2')));
      await tester.pump();
      counts.stop();
      expect(_shown(tester, 'Column 2'), 1);
      expect(counts.of(TableBlock), 0);
      expect(counts.of(Table), 0);
    });
  });

  group('a right-click', () {
    testDesktop('on a cell opens its row’s and column’s menu, all in view', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      await tester.tapAt(
        tester.getCenter(find.text('2')),
        buttons: kSecondaryButton,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pumpAndSettle();
      final menu = tester.getRect(find.byType(MenuCard));
      expect(menu.contains(tester.getCenter(_entry('Insert row above'))), isTrue);
      expect(menu.contains(tester.getCenter(_entry('Delete column'))), isTrue);
      await tester.tap(_entry('Move row down'));
      await tester.pumpAndSettle();
      expect(_grid(_tableIn(editor)), ['A B C', '4 5 6', '1 2 3']);
    });

    testDesktop('on the text being edited keeps paste, and adds rows and columns', (tester) async {
      await openPage(tester, doc([_table()]));
      await tester.tap(find.text('2'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(of: find.byType(Table), matching: find.byType(TextField)),
        buttons: kSecondaryButton,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pumpAndSettle();
      expect(find.text('Select all'), findsOneWidget);
      await tester.tap(find.text('Rows and columns'));
      await tester.pumpAndSettle();
      expect(_entry('Insert column left'), findsOneWidget);
    });
  });

  group('on touch', () {
    testWidgets('there are no bars, and the cell’s button moves a row', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      expect(_bar('Column 1'), findsNothing);
      await tester.tap(find.text('1'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Rows and columns'));
      await tester.pumpAndSettle();
      await tester.tap(_entry('Move row down'));
      await tester.pumpAndSettle();
      expect(_grid(_tableIn(editor)), ['A B C', '4 5 6', '1 2 3']);
    });

    testWidgets('typing after a move never writes over the row that came there', (tester) async {
      await openPage(tester, doc([_table()]));
      await tester.tap(find.text('1'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Rows and columns'));
      await tester.pumpAndSettle();
      await tester.tap(_entry('Move row down'));
      await tester.pumpAndSettle();
      final field = find.descendant(of: find.byType(Table), matching: find.byType(TextField));
      expect(tester.widget<TextField>(field).controller!.text, '4');
    });

    testWidgets('typing keeps its place in the cell', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      await tester.tap(find.text('1'));
      await tester.pumpAndSettle();
      final field = find.descendant(of: find.byType(Table), matching: find.byType(TextField));
      final text = tester.widget<TextField>(field).controller!;
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(text: 'x1', selection: TextSelection.collapsed(offset: 1)),
      );
      await tester.pumpAndSettle();
      expect(text.selection.baseOffset, 1);
      expect(_grid(_tableIn(editor))[1], 'x1 2 3');
    });
  });
}
