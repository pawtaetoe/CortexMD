// A page's sub-pages as a Table and a Kanban board: the row maths, the page menu's view
// switch, sorting, filtering, inline edits, grouping, moves and render scope.
import 'package:cortexmd/src/folder/folder_rows.dart';
import 'package:cortexmd/src/ui/folder/folder_table.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

FolderRow _row(String title, Map<String, Object?> properties) =>
    FolderRow(path: '$title.md', title: title, rev: 'r', properties: properties);

// Projects' two sub-pages, with statuses, tags and a priority.
FakeBackend _projects() => FakeBackend()
  ..properties['Projects/Native app.md'] = {
    'status': 'active',
    'tags': ['flutter'],
    'priority': 2,
  }
  ..properties['Projects/Editor spike.md'] = {'status': 'backlog', 'priority': 10};

Future<void> _showAs(WidgetTester tester, String view) async {
  await tester.tap(find.text('Projects'));
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Show as $view'));
  await tester.pumpAndSettle();
}

void main() {
  group('folder rows', () {
    test('columns lead with the keys the property bar knows, then the rest by name', () {
      final rows = [
        _row('A', {'zeta': 1, 'date': '2026-12-08', 'status': 'done', 'title': 'x'}),
        _row('B', {'alpha': true, 'tags': <Object?>[]}),
      ];
      expect(tableColumns(rows), ['status', 'tags', 'date', 'alpha', 'zeta']);
    });

    test('sorting puts empty cells last either way and numbers by value', () {
      final rows = [
        _row('Ten', {'n': 10}),
        _row('None', {}),
        _row('Two', {'n': 2}),
      ];
      List<String> titles(FolderSort sort) => [for (final row in sortRows(rows, sort)) row.title];
      expect(titles(const FolderSort('n')), ['Two', 'Ten', 'None']);
      expect(titles(const FolderSort('n', -1)), ['Ten', 'Two', 'None']);
      expect(titles(const FolderSort('status')), ['None', 'Ten', 'Two']);
    });

    test('status groups list all five in order, others by name, then No status', () {
      final groups = groupRows([
        _row('A', {'status': 'parked'}),
        _row('B', {'status': 'done'}),
        _row('C', {}),
      ], 'status');
      expect(
        [for (final group in groups) group.label],
        ['Active', 'Review', 'Backlog', 'Done', 'Archived', 'parked', 'No status'],
      );
      expect(groups[3].rows.single.title, 'B');
    });

    test('typed text keeps a number a number and blank removes the key', () {
      expect(typedValue('12', 3), 12);
      expect(typedValue('12', 'x'), '12');
      expect(typedValue('  ', 3), isNull);
    });
  });

  testWidgets('the page menu shows a page as a table of its sub-pages', (tester) async {
    await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');

    expect(find.text('Native app'), findsWidgets);
    expect(find.text('Editor spike'), findsWidgets);
    expect(find.text('Active'), findsOneWidget);
    expect(find.text('flutter'), findsOneWidget);
    expect(shellWorkspace(tester).views.of('Projects.md').value.name, 'table');
  });

  testWidgets('menu entries sit on a Material, so their text keeps the theme', (tester) async {
    await pumpShell(tester, backend: _projects());
    await tester.tap(find.text('Projects'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    final entry = find.text('Show as table');
    expect(find.ancestor(of: entry, matching: find.byType(Material)), findsWidgets);
    final style = DefaultTextStyle.of(tester.element(entry)).style;
    expect(style.decoration, isNot(TextDecoration.underline));
  });

  testWidgets('a header sorts, again to reverse, and the filter narrows the rows', (tester) async {
    await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');
    double top(String title) => tester.getTopLeft(find.text(title).last).dy;

    await tester.tap(find.text('priority'));
    await tester.pumpAndSettle();
    expect(top('Native app'), lessThan(top('Editor spike')));
    await tester.tap(find.text('priority'));
    await tester.pumpAndSettle();
    expect(top('Editor spike'), lessThan(top('Native app')));

    await tester.enterText(find.widgetWithText(TextField, 'Filter'), 'flutter');
    await tester.pumpAndSettle();
    expect(find.text('Editor spike'), findsNothing);
    expect(find.text('Native app'), findsOneWidget);
  });

  testWidgets('a cell edits in place and a status comes from a menu', (tester) async {
    final backend = await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');

    await tester.tap(find.bySemanticsLabel(RegExp(r'^priority of Native app')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, '5');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(backend.properties['Projects/Native app.md']!['priority'], 5);

    await tester.tap(find.bySemanticsLabel(RegExp(r'^Status of Editor spike')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    expect(backend.properties['Projects/Editor spike.md']!['status'], 'done');
  });

  testWidgets('a failed edit says which page and property, and the cell goes back', (tester) async {
    final backend = await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');
    backend.failEdit = 'The page changed elsewhere.';

    await tester.tap(find.bySemanticsLabel(RegExp(r'^Status of Editor spike')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();

    expect(
      find.text('Couldn’t change Status of “Editor spike”. The page changed elsewhere.'),
      findsOneWidget,
    );
    expect(find.text('Backlog'), findsOneWidget);
  });

  testWidgets('the board groups by status and a card moves to another column', (tester) async {
    final backend = await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'kanban');

    expect(find.text('Group by Status'), findsOneWidget);
    // The columns past the window's edge build as they scroll in.
    for (final column in ['Active', 'Review', 'Backlog', 'Done']) {
      expect(find.text(column), findsOneWidget);
    }

    await tester.tap(find.bySemanticsLabel('Move Editor spike'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Move to Review'));
    await tester.pumpAndSettle();
    expect(backend.properties['Projects/Editor spike.md']!['status'], 'review');

    final card = tester.getCenter(find.text('Native app').last);
    final done = tester.getCenter(find.text('Done'));
    final gesture = await tester.startGesture(card);
    await tester.pump(const Duration(milliseconds: 50));
    await gesture.moveTo(Offset(done.dx, card.dy));
    await gesture.moveTo(Offset(done.dx, card.dy + 1));
    await gesture.up();
    await tester.pumpAndSettle();
    expect(backend.properties['Projects/Native app.md']!['status'], 'done');
  });

  testWidgets('the view follows the page and comes back on the next launch', (tester) async {
    final backend = _projects();
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'kanban');
    await tester.pumpWidget(const SizedBox());

    await pumpShell(tester, backend: FakeBackend(device: backend.device));
    expect(shellWorkspace(tester).views.of('Projects.md').value.name, 'kanban');
  });

  testWidgets('sorting the table rebuilds its rows, not the sidebar or the tabs', (tester) async {
    await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');

    final counts = BuildCounts()..start();
    await tester.tap(find.text('priority'));
    await tester.pumpAndSettle();
    counts.stop();

    expect(counts.of(FolderTable), 0);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(TabStrip), 0);
    expect(counts.of(FolderCell), greaterThan(0));
  });

  testWidgets('Esc drops an edit without writing', (tester) async {
    final backend = await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');

    await tester.tap(find.bySemanticsLabel(RegExp(r'^priority of Native app')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, '99');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    expect(backend.propertyEdits, isEmpty);
  });
}
