// A table's rows and columns (docs/03 §3; React's tableMenu): duplicating and clearing a
// row or column, the Row and Column groups in a cell's menu and in the block menu opened
// from a cell, what can't apply greyed out, dragging a + bar to add several, and how
// little these rebuild.
import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/table_ops.dart';
import 'package:cortexmd/src/editor/widgets/editor_overlay.dart';
import 'package:cortexmd/src/editor/widgets/floating_menu.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/table_block.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

Map<String, Object?> _table() => {
  'type': 'table',
  'content': [
    for (final (kind, cells) in [
      ('tableHeader', ['A', 'B']),
      ('tableCell', ['1', '2']),
    ])
      {
        'type': 'tableRow',
        'content': [
          for (final cell in cells)
            {
              'type': kind,
              'content': [p(cell)],
            },
        ],
      },
  ],
};

Map<String, Object?> _tableOf(Map<String, Object?> body) =>
    ((body['content'] as List).firstWhere((node) => (node as Map)['type'] == 'table') as Map)
        .cast<String, Object?>();

// Each row's cells' text, '' for an empty one.
List<List<String>> _grid(Map<String, Object?> table) => [
  for (var row = 0; row < rowCount(table); row++)
    [
      for (var column = 0; column < columnCount(table); column++)
        ((cellContent(table, row, column)?.firstOrNull as Map?)?['text'] as String?) ?? '',
    ],
];

List<String> _kinds(Map<String, Object?> table) => [
  for (final row in table['content']! as List)
    ((row as Map)['content'] as List).first['type'] as String,
];

Future<void> _editCell(WidgetTester tester, String text) async {
  await tester.tap(find.text(text));
  await tester.pumpAndSettle();
}

Future<void> _cellMenu(WidgetTester tester) async {
  await tester.tap(find.byTooltip('Rows and columns'));
  await tester.pumpAndSettle();
}

Future<void> _pick(WidgetTester tester, String label, {int at = 0}) async {
  await tester.tap(
    find.descendant(of: find.byType(KeyboardMenu), matching: find.text(label)).at(at),
  );
  await tester.pumpAndSettle();
}

Finder _entry(String label) =>
    find.descendant(of: find.byType(KeyboardMenu), matching: find.bySemanticsLabel(label));

void main() {
  group('table changes', () {
    test('a duplicated header row comes in below as a body row', () {
      final table = duplicateRow(_table(), 0);
      expect(_grid(table), [
        ['A', 'B'],
        ['A', 'B'],
        ['1', '2'],
      ]);
      expect(_kinds(table), ['tableHeader', 'tableCell', 'tableCell']);
    });

    test('a duplicated column comes in on its right, header and all', () {
      final table = duplicateColumn(_table(), 0);
      expect(_grid(table), [
        ['A', 'A', 'B'],
        ['1', '1', '2'],
      ]);
      expect(isHeader(table, 0, 1), isTrue);
    });

    test('clearing empties the cells and keeps them', () {
      expect(_grid(clearRow(_table(), 1)), [
        ['A', 'B'],
        ['', ''],
      ]);
      expect(_grid(clearColumn(_table(), 1)), [
        ['A', ''],
        ['1', ''],
      ]);
      expect(isRowEmpty(clearRow(_table(), 1), 1), isTrue);
      expect(isColumnEmpty(_table(), 1), isFalse);
    });

    test('the header row and the last body row stay', () {
      expect(canInsertRowAbove(0), isFalse);
      expect(canDeleteRow(_table(), 0), isFalse);
      expect(canDeleteRow(_table(), 1), isFalse);
      expect(canDeleteRow(addRow(_table(), 2), 1), isTrue);
      expect(canDeleteColumn(removeColumn(_table(), 1)), isFalse);
    });
  });

  group('a cell’s menu', () {
    testWidgets('lists Row and Column, and duplicates a row', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      await _editCell(tester, '1');
      await _cellMenu(tester);
      expect(
        find.descendant(of: find.byType(KeyboardMenu), matching: find.text('Row')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: find.byType(KeyboardMenu), matching: find.text('Column')),
        findsOneWidget,
      );
      await _pick(tester, 'Duplicate row');
      expect(_grid(_tableOf(bodyOf(editor))), [
        ['A', 'B'],
        ['1', '2'],
        ['1', '2'],
      ]);
    });

    testWidgets('clears a column’s contents', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      await _editCell(tester, '2');
      await _cellMenu(tester);
      // The second “Clear contents” is the column’s, below the fold of a finger’s tall rows.
      await tester.drag(
        find.descendant(of: find.byType(KeyboardMenu), matching: find.byType(Scrollable)).first,
        const Offset(0, -400),
      );
      await tester.pumpAndSettle();
      await _pick(tester, 'Clear contents', at: 1);
      expect(_grid(_tableOf(bodyOf(editor))), [
        ['A', ''],
        ['1', ''],
      ]);
    });

    testWidgets('greys out what can’t apply to the header row', (tester) async {
      final semantics = tester.ensureSemantics();
      final (editor, _) = await openPage(tester, doc([_table()]));
      await _editCell(tester, 'A');
      await _cellMenu(tester);
      final off = isSemantics(hasEnabledState: true, isEnabled: false);
      expect(tester.getSemantics(_entry('Insert row above')), off);
      expect(tester.getSemantics(_entry('Delete row')), off);
      await _pick(tester, 'Insert row above');
      expect(find.byType(KeyboardMenu), findsOneWidget);
      expect(rowCount(_tableOf(bodyOf(editor))), 2);
      semantics.dispose();
    });
  });

  testWidgets('Ctrl+/ in a cell opens the block menu with its Row and Column', (tester) async {
    await openPage(tester, doc([_table()]));
    await _editCell(tester, 'A');
    await press(tester, LogicalKeyboardKey.slash, control: true);
    await tester.pumpAndSettle();
    final menu = find.byType(KeyboardMenu);
    for (final heading in ['Row', 'Column']) {
      expect(find.descendant(of: menu, matching: find.text(heading)), findsOneWidget);
    }
    // The block's own actions follow.
    await tester.scrollUntilVisible(
      find.descendant(of: menu, matching: find.text('Move up')),
      60,
      scrollable: find.descendant(of: menu, matching: find.byType(Scrollable)),
    );
    expect(find.descendant(of: menu, matching: find.text('Actions')), findsOneWidget);
  });

  testWidgets('Enter there runs the first that applies: Insert row below', (tester) async {
    final (editor, _) = await openPage(tester, doc([_table()]));
    await _editCell(tester, 'A');
    await press(tester, LogicalKeyboardKey.slash, control: true);
    await tester.pumpAndSettle();
    await press(tester, LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(find.byType(KeyboardMenu), findsNothing);
    await tester.pumpAndSettle();
    expect(_grid(_tableOf(bodyOf(editor))), [
      ['A', 'B'],
      ['', ''],
      ['1', '2'],
    ]);
  });

  group('the + bars', () {
    Finder rowBar() => find.bySemanticsLabel('Add a row. Drag to add several.');

    testWidgets('a drag adds one row per row passed, and back takes them away', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      final step = tester.getSize(find.byType(Table)).height / 2;
      final drag = await tester.startGesture(tester.getCenter(rowBar()));
      await drag.moveBy(const Offset(0, 20));
      await tester.pump();
      await drag.moveBy(Offset(0, step * 3));
      await tester.pump();
      expect(rowCount(_tableOf(bodyOf(editor))), 5);
      await drag.moveBy(Offset(0, -step * 2));
      await tester.pump();
      expect(rowCount(_tableOf(bodyOf(editor))), 3);
      await drag.up();
      await tester.pumpAndSettle();
      expect(_grid(_tableOf(bodyOf(editor))).last, ['', '']);
    });

    testWidgets('dragging back keeps a row typed in meanwhile', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      final step = tester.getSize(find.byType(Table)).height / 2;
      final drag = await tester.startGesture(tester.getCenter(rowBar()));
      await drag.moveBy(const Offset(0, 20));
      await drag.moveBy(Offset(0, step));
      await tester.pump();
      final lineId = editor.idAt(0);
      final filled = setCell(_tableOf(bodyOf(editor)), 2, 0, [text('kept')]);
      editor.replaceAtom(lineId, filled, typed: false);
      await tester.pump();
      await drag.moveBy(Offset(0, -step * 2));
      await drag.up();
      await tester.pumpAndSettle();
      expect(_grid(_tableOf(bodyOf(editor))).last, ['kept', '']);
    });

    testWidgets('a tap adds one column', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      await tester.tap(find.bySemanticsLabel('Add a column. Drag to add several.'));
      await tester.pumpAndSettle();
      expect(columnCount(_tableOf(bodyOf(editor))), 3);
    });
  });

  group('without a pointer', () {
    testWidgets('a cell in focus takes Enter to edit', (tester) async {
      await openPage(tester, doc([_table()]));
      Focus.of(tester.element(find.text('1'))).requestFocus();
      await tester.pump();
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(find.descendant(of: find.byType(Table), matching: find.byType(TextField)), findsOne);
    });

    testWidgets('a column’s border in focus moves 16 px a press of the arrow keys', (tester) async {
      final semantics = tester.ensureSemantics();
      await openPage(tester, doc([_table()]));
      final edge = find.bySemanticsLabel('Column width').first;
      Focus.of(tester.element(find.descendant(of: edge, matching: find.byType(MouseRegion)).first))
          .requestFocus();
      await tester.pump();
      final before = tester.getTopLeft(find.text('B')).dx;
      await press(tester, LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(find.text('B')).dx, before + 16);
      await press(tester, LogicalKeyboardKey.arrowLeft);
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(find.text('B')).dx, before);
      semantics.dispose();
    });
  });

  group('render scope', () {
    testWidgets('opening a cell’s menu rebuilds no line or page', (tester) async {
      await openPage(tester, doc([p('before'), _table(), p('after')]));
      await _editCell(tester, '1');
      final counts = BuildCounts()..start();
      await _cellMenu(tester);
      counts.stop();
      expect(find.byType(KeyboardMenu), findsOneWidget);
      expect(counts.of(TableBlock), 0);
      expect(counts.of(LineBody), 0);
      expect(counts.of(LineRow), 0);
      expect(counts.of(PageBody), 0);
      expect(counts.of(Sidebar), 0);
    });

    testWidgets('a row added by dragging rebuilds the table’s line alone', (tester) async {
      await openPage(tester, doc([p('before'), _table(), p('after')]));
      final step = tester.getSize(find.byType(Table)).height / 2;
      final drag = await tester.startGesture(
        tester.getCenter(find.bySemanticsLabel('Add a row. Drag to add several.')),
      );
      await drag.moveBy(const Offset(0, 20));
      await tester.pump();
      final counts = BuildCounts()..start();
      await drag.moveBy(Offset(0, step));
      await tester.pump();
      counts.stop();
      await drag.up();
      expect(counts.of(TableBlock), lessThanOrEqualTo(1));
      expect(counts.of(LineBody), lessThanOrEqualTo(1));
      expect(counts.of(PageBody), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(EditorOverlay), 0);
    });
  });
}
