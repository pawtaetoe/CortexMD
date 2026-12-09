// A page's sub-pages as a Table and a Kanban board: the row maths, the page menu's view
// switch, sorting, filtering, inline edits, grouping, moves and render scope.
import 'package:cortexmd/src/folder/folder_rows.dart';
import 'package:cortexmd/src/folder/saved_views.dart';
import 'package:cortexmd/src/rust/api/saved_views.dart';
import 'package:cortexmd/src/state/folder_state.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/choice_strip.dart';
import 'package:cortexmd/src/ui/folder/folder_board.dart';
import 'package:cortexmd/src/ui/folder/folder_gallery.dart';
import 'package:cortexmd/src/ui/folder/folder_list.dart';
import 'package:cortexmd/src/ui/folder/folder_table.dart';
import 'package:cortexmd/src/ui/folder/folder_view.dart';
import 'package:cortexmd/src/ui/folder/view_tabs.dart';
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
  await tester.tap(find.bySemanticsLabel('Show as $view'));
  await tester.pumpAndSettle();
  // A layout choice leaves the menu open, so close it.
  await tester.tapAt(const Offset(1400, 880));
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

    test('a filter being written keeps nothing out until it is whole', () {
      FolderViewFilter filter(String condition, [String? value]) =>
          FolderViewFilter(property: 'due', condition: condition, value: value);
      expect(isComplete(filter('is')), isFalse);
      expect(isComplete(filter('is', 'x')), isTrue);
      expect(isComplete(filter('before', '2026-12')), isFalse);
      expect(isComplete(filter('before', '2026-12-01')), isTrue);
      expect(isComplete(filter('is empty')), isTrue);
    });

    test('a new view takes a free name, any case', () {
      expect(freeName('Gallery', ['Table']), 'Gallery');
      expect(freeName('Gallery', ['gallery', 'Gallery 2']), 'Gallery 3');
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
    final entry = find.text('Layout');
    expect(find.ancestor(of: entry, matching: find.byType(Material)), findsWidgets);
    final style = DefaultTextStyle.of(tester.element(entry)).style;
    expect(style.decoration, isNot(TextDecoration.underline));
  });

  testWidgets('a header sorts, again to reverse, and the search narrows the rows', (tester) async {
    await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');
    double top(String title) => tester.getTopLeft(find.text(title).last).dy;

    await tester.tap(find.text('priority'));
    await tester.pumpAndSettle();
    expect(top('Native app'), lessThan(top('Editor spike')));
    await tester.tap(find.text('priority'));
    await tester.pumpAndSettle();
    expect(top('Editor spike'), lessThan(top('Native app')));

    await tester.enterText(find.widgetWithText(TextField, 'Search'), 'flutter');
    await tester.pumpAndSettle();
    expect(find.text('Editor spike'), findsNothing);
    expect(find.text('Native app'), findsOneWidget);
  });

  testWidgets('a filter keeps the rows matching it, and the first view saves it', (tester) async {
    final backend = await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');

    await tester.tap(find.text('Filter'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a filter'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'Value'), 'active');
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Close').last);
    await tester.pumpAndSettle();
    expect(find.text('Editor spike'), findsNothing);
    expect(find.text('Filter (1)'), findsOneWidget);
    // With no saved views the filter is the page's own, written nowhere.
    await tester.pump(saveDelay);
    expect(backend.viewSaves, isEmpty);

    await tester.tap(find.text('Add a view'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Gallery').last);
    await tester.pumpAndSettle();
    await tester.pump(saveDelay);
    await tester.pumpAndSettle();
    final (path, views) = backend.viewSaves.single;
    expect(path, 'Projects.md');
    expect(views.single.name, 'Gallery');
    expect(views.single.layout, 'gallery');
    expect(views.single.filters.single.value, 'active');
    expect(shellWorkspace(tester).views.of('Projects.md').value, PageMode.gallery);
  });

  testWidgets('saved views show as tabs, and a tab opens its view', (tester) async {
    final backend = _projects()
      ..savedViews['Projects.md'] = [
        const SavedFolderView(name: 'All', layout: 'table', filters: [], sorts: []),
        const SavedFolderView(
          name: 'Backlog',
          layout: 'list',
          filters: [FolderViewFilter(property: 'status', condition: 'is', value: 'backlog')],
          sorts: [],
        ),
      ];
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');
    expect(find.byType(FolderTable), findsOneWidget);
    expect(find.text('Native app'), findsWidgets);

    await tester.tap(find.bySemanticsLabel('Open the view Backlog'));
    await tester.pumpAndSettle();
    expect(find.byType(FolderList), findsOneWidget);
    expect(find.text('Native app'), findsNothing);
    expect(find.text('Editor spike'), findsOneWidget);
    expect(shellWorkspace(tester).openViews.of('Projects.md').value, 'Backlog');
    expect(shellWorkspace(tester).views.of('Projects.md').value, PageMode.list);
  });

  testWidgets('a views file read in part shows a plain warning and is left alone', (tester) async {
    final backend = _projects()
      ..savedViews['Projects.md'] = [
        const SavedFolderView(name: 'All', layout: 'table', filters: [], sorts: []),
      ]
      ..viewWarnings['Projects.md'] = ['View 2 has a layout CortexMD doesn’t know: “timeline”.'];
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');
    await tester.pump(saveDelay);

    expect(find.textContaining('couldn’t be read'), findsOneWidget);
    expect(find.textContaining('“timeline”'), findsOneWidget);
    expect(find.text('Native app'), findsWidgets);
    expect(backend.viewSaves, isEmpty);
  });

  testWidgets('a relation shows its pages as chips that open them', (tester) async {
    final backend = _projects();
    backend.properties['Projects/Native app.md']!['owner'] = '[[Journal]]';
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'list');
    await tester.tap(find.text('Show properties'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('owner'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Close').last);
    await tester.pumpAndSettle();

    await tester.tap(find.bySemanticsLabel('Open Journal'));
    await tester.pumpAndSettle();
    final shown = shellWorkspace(tester).tabs.active.target.value;
    expect(shown, isA<PageTarget>());
    expect((shown as PageTarget).path, 'Journal.md');
  });

  testWidgets('a text cell links a page chosen in the picker, as a plain [[link]]', (tester) async {
    final backend = _projects();
    backend.properties['Projects/Native app.md']!['owner'] = 'me';
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');

    await tester.tap(find.bySemanticsLabel(RegExp(r'^owner of Native app')));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Link a page'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Link Journal'));
    await tester.pumpAndSettle();

    expect(backend.properties['Projects/Native app.md']!['owner'], '[[Journal]]');
    expect(find.bySemanticsLabel('Open Journal'), findsOneWidget);
  });

  testWidgets('the gallery shows a card per sub-page with its text', (tester) async {
    final backend = _projects()
      ..previews['Projects/Native app.md'] = (null, 'Build the Flutter shell first.');
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'gallery');

    expect(find.byType(FolderGallery), findsOneWidget);
    expect(find.text('Build the Flutter shell first.'), findsOneWidget);
    expect(find.bySemanticsLabel('Open Editor spike'), findsOneWidget);
  });

  testWidgets('changing a filter redraws the view body, not the tabs or toolbar', (tester) async {
    await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');
    await tester.tap(find.text('Filter'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a filter'));
    await tester.pumpAndSettle();

    final counts = BuildCounts()..start();
    await tester.enterText(find.widgetWithText(TextField, 'Value'), 'backlog');
    await tester.pumpAndSettle();
    counts.stop();

    expect(find.text('Native app'), findsNothing);
    expect(counts.of(FolderView), 0);
    expect(counts.of(ViewTabs), 0);
    // The toolbar's strip stays; the panel's own buttons redraw with it.
    expect(counts.of(ChoiceStrip<PageMode>), 0);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(TabStrip), 0);
    expect(counts.of(FolderCell), greaterThan(0));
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

  testWidgets('the Menu key and Shift+F10 on a focused card open its move menu', (tester) async {
    final backend = await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'kanban');
    final card = find.descendant(of: find.byType(FolderBoard), matching: find.text('Editor spike'));
    Focus.of(tester.element(card)).requestFocus();
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.contextMenu);
    await tester.pumpAndSettle();
    expect(find.text('Move to Review'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Move to Review'), findsNothing);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.f10);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Move to Review'));
    await tester.pumpAndSettle();
    expect(backend.properties['Projects/Editor spike.md']!['status'], 'review');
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
