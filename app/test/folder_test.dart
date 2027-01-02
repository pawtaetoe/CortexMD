// A page's sub-pages as a Table and a Kanban board: the row maths, the page menu's view
// switch, sorting, filtering, inline edits, grouping, moves and render scope.
import 'package:cortexmd/src/folder/folder_rows.dart';
import 'package:cortexmd/src/folder/property_types.dart';
import 'package:cortexmd/src/folder/saved_views.dart';
import 'package:cortexmd/src/rust/api/saved_views.dart';
import 'package:cortexmd/src/state/folder_state.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/choice_strip.dart';
import 'package:cortexmd/src/ui/folder/folder_board.dart';
import 'package:cortexmd/src/ui/folder/folder_gallery.dart';
import 'package:cortexmd/src/ui/folder/folder_list.dart';
import 'package:cortexmd/src/ui/folder/folder_table.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/page/property_fields.dart' show StatusChip;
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

// The cell being edited.
final _cellField = find.descendant(of: find.byType(FolderCell), matching: find.byType(TextField));

Future<void> _showAs(WidgetTester tester, String view) async {
  await tester.tap(find.text('Projects'));
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Show as $view'));
  await tester.pumpAndSettle();
  // A layout choice leaves the menu open, so close it. Escape, as a click outside would
  // land on the menu, now as wide as its widest label.
  await tester.sendKeyEvent(LogicalKeyboardKey.escape);
  await tester.pumpAndSettle();
}

void main() {
  // The gallery's cards show their properties as the list's lines do.
  for (final view in ['table', 'list', 'kanban']) {
    testWidgets('a status has its colours in the $view', (tester) async {
      await pumpShell(tester, backend: _projects());
      await _showAs(tester, view);
      final chip = find.widgetWithText(StatusChip, 'Active');
      expect(chip, findsWidgets);
      final words = tester.widget<Text>(
        find.descendant(of: chip.first, matching: find.text('Active')),
      );
      final palette = Palette.of(tester.element(chip.first));
      expect(words.style!.color, palette.muted);
    });
  }

  group('folder rows', () {
    test('columns lead with the keys the property bar knows, then the rest by name', () {
      final rows = [
        _row('A', {'zeta': 1, 'date': '2026-12-08', 'status': 'done', 'title': 'x'}),
        _row('B', {'alpha': true, 'tags': <Object?>[]}),
      ];
      expect(tableColumns(rows), ['status', 'tags', 'date', 'alpha', 'zeta']);
    });

    test('a property is offered the conditions that suit its type, one of no known type all', () {
      const compared = ['is', 'is not', 'is empty', 'is not empty'];
      const typed = ['is', 'is not', 'contains', 'is empty', 'is not empty'];
      const dated = [...compared, 'before', 'after'];
      List<String> defined(PropertyType type) => conditionsFor('own', definition('own', type));

      expect(defined(PropertyType.text), typed);
      expect(defined(PropertyType.url), typed);
      expect(defined(PropertyType.multiSelect), typed);
      expect(defined(PropertyType.number), compared);
      expect(defined(PropertyType.select), compared);
      expect(defined(PropertyType.date), dated);
      expect(defined(PropertyType.checkbox), ['checked', 'unchecked']);

      expect(conditionsFor('title', null), typed);
      expect(conditionsFor('tags', null), typed);
      expect(conditionsFor('status', null), compared);
      expect(conditionsFor('date', null), dated);
      expect(conditionsFor('own', null), hasLength(9));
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

    test('names compare with their numbers by value, any case', () {
      expect(compareNatural('Item 2', 'Item 10'), lessThan(0));
      expect(compareNatural('Item 10', 'Item 2'), greaterThan(0));
      expect(compareNatural('Item 1', 'Item 1'), 0);
      // A leading zero doesn't change a number's value.
      expect(compareNatural('Item 02', 'Item 3'), lessThan(0));
      expect(compareNatural('apple', 'Banana'), lessThan(0));
      // A name that is the start of another comes first.
      expect(compareNatural('Item', 'Item 1'), lessThan(0));
      expect(compareNatural('Item 1a', 'Item 1b'), lessThan(0));
      expect(compareNatural('Item 9', 'Item 10 b'), lessThan(0));
    });

    test('rows with no sort, or sorted by name, come in natural order, untitled last', () {
      final rows = [_row('Item 10', {}), _row('', {}), _row('Item 2', {}), _row('item 1', {})];
      List<String> titles(List<FolderRow> sorted) => [for (final row in sorted) row.title];
      expect(titles(inNameOrder(rows, const [])), ['item 1', 'Item 2', 'Item 10', '']);
      expect(
        titles(inNameOrder(rows, const [FolderViewSort(property: 'title', descending: false)])),
        ['item 1', 'Item 2', 'Item 10', ''],
      );
      expect(
        titles(inNameOrder(rows, const [FolderViewSort(property: 'title', descending: true)])),
        ['Item 10', 'Item 2', 'item 1', ''],
      );
    });

    test('a sort by another property keeps the order it came in', () {
      final rows = [_row('B', {}), _row('A', {})];
      final sorted = inNameOrder(rows, const [
        FolderViewSort(property: 'priority', descending: false),
      ]);
      expect(sorted, same(rows));
    });

    test('a property key with no known name is shown as words', () {
      expect(columnLabel('priority'), 'Priority');
      expect(columnLabel('due_date'), 'Due date');
      expect(columnLabel('read-by'), 'Read by');
      expect(columnLabel('status'), 'Status');
      expect(columnLabel('write_policy'), 'Agent access');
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

    await tester.tap(find.text('Priority'));
    await tester.pumpAndSettle();
    expect(top('Native app'), lessThan(top('Editor spike')));
    await tester.tap(find.text('Priority'));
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
    await tester.tap(find.bySemanticsLabel(RegExp(r'^Value: ')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Active').last);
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
    await tester.tap(find.text('Owner'));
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

    await tester.tap(find.bySemanticsLabel(RegExp(r'^Owner of Native app')));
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

  testWidgets('a gallery card makes room for its lines at twice the text size', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    final backend = _projects()
      ..previews['Projects/Native app.md'] = (null, 'Build the Flutter shell first.');
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'gallery');
    await tester.tap(find.text('Show properties'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Status'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Close').last);
    await tester.pumpAndSettle();

    // A line too tall for its slot would overflow its card and throw here.
    expect(tester.takeException(), isNull);
    expect(find.byType(FolderGallery), findsOneWidget);
    expect(find.text('Active'), findsOneWidget);
  });

  testWidgets('table rows and list lines grow with twice the text size', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await pumpShell(tester, backend: _projects());
    final row = find.byKey(const ValueKey('Projects/Native app.md'));
    // The 36 px line at the text size the app lets through.
    double scaled() => MediaQuery.textScalerOf(tester.element(row)).scale(36);

    await _showAs(tester, 'table');
    expect(tester.takeException(), isNull);
    expect(scaled(), greaterThan(36));
    expect(tester.getSize(row).height, closeTo(scaled(), 0.01));
    shellWorkspace(tester).views.set('Projects.md', PageMode.list);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(tester.getSize(row).height, closeTo(scaled(), 0.01));
  });

  testWidgets('a read-only folder offers no property edits in the Table header', (tester) async {
    final backend = _projects();
    await pumpShell(tester, backend: backend);
    backend.propertyDefs['Projects.md'] = [
      const PropertyDefinition(name: 'priority', kind: 'number', choices: []),
    ];
    shellWorkspace(tester).vaultReadOnly.value = true;
    await _showAs(tester, 'table');

    expect(find.text('Priority'), findsOneWidget);
    expect(find.bySemanticsLabel('Add a property'), findsNothing);
    expect(find.bySemanticsLabel('More for the property Priority'), findsNothing);
  });

  testWidgets('Undo of a deleted view puts it back after the page has closed', (tester) async {
    final backend = _projects()
      ..savedViews['Projects.md'] = [
        const SavedFolderView(name: 'All', layout: 'table', filters: [], sorts: []),
        const SavedFolderView(name: 'Backlog', layout: 'list', filters: [], sorts: []),
      ];
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');
    await tester.tap(find.bySemanticsLabel('More for the view Backlog'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();

    await shellWorkspace(tester).openPage('Journal.md', 'Journal');
    await tester.pumpAndSettle();
    expect(find.byType(FolderView), findsNothing);
    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();

    expect(tester.takeException(), isNull);
    expect([for (final view in backend.savedViews['Projects.md']!) view.name], ['All', 'Backlog']);
  });

  test('with no saved views, a renamed or deleted property follows into the view', () async {
    final backend = FakeBackend()
      ..properties['Projects/Native app.md'] = {'stage': 'Build'}
      ..propertyDefs['Projects.md'] = [
        const PropertyDefinition(name: 'stage', kind: 'select', choices: ['Build']),
      ];
    final folder = FolderState(backend, 'Projects.md', layout: PageMode.table);
    addTearDown(folder.dispose);
    await folder.load();
    folder.change(
      folder.view.value.copyWith(
        filters: const [FolderViewFilter(property: 'stage', condition: 'is', value: 'Build')],
        shown: () => ['stage'],
      ),
    );
    await folder.query();
    expect([for (final row in folder.rows.value) row.title], ['Native app']);

    await folder.renameProperty('stage', 'Phase');
    expect(folder.view.value.filters.single.property, 'Phase');
    expect(folder.view.value.shown, ['Phase']);
    expect([for (final row in folder.rows.value) row.title], ['Native app']);

    await folder.deleteProperty('Phase');
    expect(folder.view.value.filters, isEmpty);
    expect(folder.view.value.shown, isEmpty);
  });

  testWidgets('changing a filter redraws the view body, not the tabs or toolbar', (tester) async {
    await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');
    await tester.tap(find.text('Filter'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a filter'));
    await tester.pumpAndSettle();

    await tester.tap(find.bySemanticsLabel(RegExp(r'^Value: ')));
    await tester.pumpAndSettle();
    final counts = BuildCounts()..start();
    await tester.tap(find.text('Backlog').last);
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

    await tester.tap(find.bySemanticsLabel(RegExp(r'^Priority of Native app')));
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

  group('a cell left with its edit open', () {
    // Priority of Native app being typed as `text`, in the page's table at `size`.
    Future<FakeBackend> typing(
      WidgetTester tester,
      String text, {
      String column = 'Priority',
      Size size = const Size(1440, 900),
      FakeBackend? backend,
    }) async {
      final opened = await pumpShell(tester, backend: backend ?? _projects(), size: size);
      shellWorkspace(tester).views.set('Projects.md', PageMode.table);
      await shellWorkspace(tester).openPage('Projects.md', 'Projects');
      await tester.pumpAndSettle();
      final cell = find.bySemanticsLabel(RegExp('^$column of Native app'));
      await tester.ensureVisible(cell);
      await tester.tap(cell);
      await tester.pumpAndSettle();
      await tester.enterText(_cellField, text);
      return opened;
    }

    Future<void> leave(WidgetTester tester) async {
      await shellWorkspace(tester).openPage('Journal.md', 'Journal');
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.byType(FolderTable), findsNothing);
    }

    Object? priority(FakeBackend backend) =>
        backend.properties['Projects/Native app.md']!['priority'];

    testWidgets('keeps it as another page opens', (tester) async {
      final backend = await typing(tester, '5');
      await leave(tester);
      expect(priority(backend), 5);
    });

    testWidgets('keeps it on Back on a phone', (tester) async {
      final backend = await typing(tester, '5', size: const Size(390, 844));
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.byType(FolderTable), findsNothing);
      expect(priority(backend), 5);
    });

    testWidgets('keeps it as the page takes another layout', (tester) async {
      final backend = await typing(tester, '5');
      shellWorkspace(tester).views.set('Projects.md', PageMode.list);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.byType(FolderList), findsOneWidget);
      expect(priority(backend), 5);
    });

    testWidgets('keeps it as the focus moves on', (tester) async {
      final backend = await typing(tester, '5');
      FocusManager.instance.primaryFocus!.unfocus();
      await tester.pumpAndSettle();
      expect(_cellField, findsNothing);
      expect(priority(backend), 5);
    });

    testWidgets('leaves its Link a page button to Tab', (tester) async {
      final backend = _projects()..properties['Projects/Native app.md']!['owner'] = 'Ada';
      await typing(tester, 'Grace', column: 'Owner', backend: backend);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      expect(_cellField, findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(find.text('Link a page to Owner of “Native app”'), findsOneWidget);
      expect(backend.properties['Projects/Native app.md']!['owner'], 'Ada');
    });

    testWidgets('writes nothing when nothing was typed', (tester) async {
      final backend = await typing(tester, 'flutter', column: 'Tags');
      await leave(tester);
      expect(backend.propertyEdits, isEmpty);
    });

    testWidgets('says why an edit failed after the page closed', (tester) async {
      final backend = await typing(tester, '5');
      backend.failEdit = 'The page changed elsewhere.';
      await leave(tester);
      expect(
        find.text('Couldn’t change Priority of “Native app”. The page changed elsewhere.'),
        findsOneWidget,
      );
    });

    testWidgets('says that text isn’t a number', (tester) async {
      final backend = _projects()
        ..propertyDefs['Projects.md'] = [definition('priority', PropertyType.number)];
      await typing(tester, '4x', backend: backend);
      await leave(tester);
      expect(
        find.text('Couldn’t change Priority of “Native app”. “4x” isn’t a number.'),
        findsOneWidget,
      );
      expect(priority(backend), 2);
    });
  });

  testWidgets('removing a filter leaves the next one showing its own value', (tester) async {
    FolderViewFilter contains(String property, String value) =>
        FolderViewFilter(property: property, condition: 'contains', value: value);
    final backend = _projects()
      ..savedViews['Projects.md'] = [
        SavedFolderView(
          name: 'All',
          layout: 'table',
          filters: [contains('title', 'Ada'), contains('tags', 'infra')],
          sorts: const [],
        ),
      ];
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');
    await tester.tap(find.text('Filter (2)'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Remove the filter on Name'));
    await tester.pumpAndSettle();

    final value = find.widgetWithText(TextField, 'infra');
    expect(value, findsOneWidget);
    expect(find.widgetWithText(TextField, 'Ada'), findsNothing);
    // Typed on, the caret stays where it was put.
    await tester.showKeyboard(value);
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(text: 'inXfra', selection: TextSelection.collapsed(offset: 3)),
    );
    await tester.pumpAndSettle();
    final field = tester.widget<TextField>(find.widgetWithText(TextField, 'inXfra'));
    expect(field.controller!.selection.baseOffset, 3);
    await tester.pump(saveDelay);
    await tester.pumpAndSettle();
    expect(backend.viewSaves.last.$2.single.filters.single.value, 'inXfra');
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

  testDesktop('the board groups by status and a card moves to another column', (tester) async {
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
    await tester.tap(find.text('Priority'));
    await tester.pumpAndSettle();
    counts.stop();

    expect(counts.of(FolderTable), 0);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(TabStrip), 0);
    expect(counts.of(FolderCell), greaterThan(0));
  });

  testWidgets('sorting the table slides each row that moved from where it showed', (tester) async {
    await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');
    double slide(String path) => tester
        .widget<Transform>(
          find.descendant(of: find.byKey(ValueKey(path)), matching: find.byType(Transform)).first,
        )
        .transform
        .getTranslation()
        .y;
    expect(slide('Projects/Editor spike.md'), 0);

    // By name Editor spike is first; by priority Native app is. Each moved one row, 48 px on
    // touch.
    await tester.tap(find.text('Priority'));
    await tester.pump();
    await tester.pump();
    expect(slide('Projects/Editor spike.md'), closeTo(-48, 0.01));
    expect(slide('Projects/Native app.md'), closeTo(48, 0.01));

    await tester.pumpAndSettle();
    expect(slide('Projects/Editor spike.md'), 0);
    expect(slide('Projects/Native app.md'), 0);
  });

  testWidgets('changing the layout crossfades instead of cutting', (tester) async {
    await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');

    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Show as kanban'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 60));
    expect(find.byType(FolderTable), findsOneWidget);
    expect(find.byType(FolderBoard), findsOneWidget);

    await tester.pumpAndSettle();
    expect(find.byType(FolderTable), findsNothing);
  });

  testWidgets('sub-pages are listed with their numbers in order, Item 10 after Item 2', (
    tester,
  ) async {
    final backend = FakeBackend()
      ..pages['local']!.addAll({
        'Projects/Item 10.md': 'Item 10',
        'Projects/Item 2.md': 'Item 2',
        'Projects/Item 1.md': 'Item 1',
      });
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');
    double top(String title) => tester.getTopLeft(find.text(title).last).dy;

    expect(top('Item 1'), lessThan(top('Item 2')));
    expect(top('Item 2'), lessThan(top('Item 10')));
  });

  testWidgets('a date shows in words in the Table and the List, not as YYYY-MM-DD', (tester) async {
    final backend = _projects();
    backend.properties['Projects/Native app.md']!['date'] = '2026-12-08';
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');
    expect(find.text('2026-12-08'), findsNothing);
    expect(find.text('Dec 8, 2026'), findsOneWidget);

    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Show as list'));
    await tester.pumpAndSettle();
    await tester.tapAt(const Offset(1400, 880));
    await tester.pumpAndSettle();
    expect(find.text('2026-12-08'), findsNothing);
    expect(find.text('Dec 8, 2026'), findsOneWidget);
    expect(find.byType(FolderList), findsOneWidget);
  });

  testWidgets('a status filter picks its value from a menu of the statuses', (tester) async {
    await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');
    await tester.tap(find.text('Filter'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a filter'));
    await tester.pumpAndSettle();

    expect(find.widgetWithText(TextField, 'Value'), findsNothing);
    await tester.tap(find.bySemanticsLabel('Value: Choose a value. Change'));
    await tester.pumpAndSettle();
    for (final status in ['Active', 'Review', 'Backlog', 'Done', 'Archived']) {
      expect(find.text(status), findsWidgets);
    }
    await tester.tap(find.text('Done').last);
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('Value: Done. Change'), findsOneWidget);
    expect(find.text('Native app'), findsNothing);
    expect(find.text('Editor spike'), findsNothing);
  });

  testWidgets('a filter on text keeps a typed value, and a date filter picks its day', (
    tester,
  ) async {
    final backend = _projects();
    backend.properties['Projects/Native app.md']!['date'] = '2026-12-08';
    backend.properties['Projects/Editor spike.md']!['date'] = '2026-12-20';
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');
    await tester.tap(find.text('Filter'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a filter'));
    await tester.pumpAndSettle();

    // What a tag contains is typed.
    await tester.tap(find.bySemanticsLabel('Property: Status. Change'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Tags').last);
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Condition: is. Change'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('contains'));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(TextField, 'Value'), findsOneWidget);
    await tester.enterText(find.widgetWithText(TextField, 'Value'), 'flut');
    await tester.pumpAndSettle();

    // A date has no "contains", so it takes its first condition, and no value.
    await tester.tap(find.bySemanticsLabel('Property: Tags. Change'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Date').last);
    await tester.pumpAndSettle();
    expect(find.text('flut'), findsNothing);
    await tester.tap(find.bySemanticsLabel('Condition: is. Change'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('is before'));
    await tester.pumpAndSettle();

    expect(find.widgetWithText(TextField, 'Value'), findsNothing);
    expect(find.text('YYYY-MM-DD'), findsNothing);
    await tester.tap(find.bySemanticsLabel('Date: empty. Change Date'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('15'));
    await tester.pumpAndSettle();

    expect(find.bySemanticsLabel(RegExp(r'^Date: (?!empty).*\. Change Date$')), findsOneWidget);
  });

  testWidgets('with no saved views the page keeps its layout strip, with them the tabs set it', (
    tester,
  ) async {
    final backend = _projects()
      ..savedViews['Projects.md'] = [
        const SavedFolderView(name: 'All', layout: 'table', filters: [], sorts: []),
        const SavedFolderView(name: 'Backlog', layout: 'list', filters: [], sorts: []),
      ];
    await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');
    expect(find.byType(ChoiceStrip<PageMode>), findsOneWidget);

    await tester.pumpWidget(const SizedBox());
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');
    expect(find.byType(ChoiceStrip<PageMode>), findsNothing);

    // The open view takes the layout at once.
    await tester.tap(find.bySemanticsLabel('More for the view All'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show as kanban'));
    await tester.pumpAndSettle();
    expect(shellWorkspace(tester).views.of('Projects.md').value, PageMode.kanban);
    expect(find.text('Group by Status'), findsOneWidget);

    // A view that isn't open is changed and saved without opening it.
    await tester.tap(find.bySemanticsLabel('More for the view Backlog'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show as gallery'));
    await tester.pumpAndSettle();
    await tester.pump(saveDelay);
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('All, open view'), findsOneWidget);
    final (_, views) = backend.viewSaves.last;
    expect([for (final view in views) view.layout], ['kanban', 'gallery']);
  });

  testWidgets('a board column adds a page that starts with the column’s status', (tester) async {
    final backend = await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'kanban');

    await tester.tap(find.bySemanticsLabel('Add a page to Review'));
    await tester.pumpAndSettle();

    expect(backend.created, 1);
    expect(backend.properties['Projects/Untitled 1.md'], {'status': 'review'});
    // It opens to be named, as a sub-page made from the sidebar does.
    expect(shellWorkspace(tester).tabs.currentPath.value, 'Projects/Untitled 1.md');
  });

  testWidgets('a board’s "No status" column adds a page with no status', (tester) async {
    final backend = _projects()..properties['Projects/Editor spike.md']!.remove('status');
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'kanban');

    final column = find.bySemanticsLabel('Add a page to No status');
    await tester.dragUntilVisible(column, find.byType(FolderBoard), const Offset(-300, 0));
    await tester.tap(column);
    await tester.pumpAndSettle();

    expect(backend.created, 1);
    expect(backend.properties['Projects/Untitled 1.md'] ?? {}, isEmpty);
  });

  for (final view in ['table', 'list', 'gallery']) {
    testWidgets('the $view has a New under it that adds a plain sub-page', (tester) async {
      final backend = await pumpShell(tester, backend: _projects());
      await _showAs(tester, view);

      final add = find.bySemanticsLabel('Add a page');
      expect(add, findsOneWidget);
      await tester.tap(add);
      await tester.pumpAndSettle();

      expect(backend.created, 1);
      expect(backend.propertyEdits, isEmpty);
      expect(shellWorkspace(tester).tabs.currentPath.value, 'Projects/Untitled 1.md');
    });
  }

  testWidgets('a folder with no sub-pages offers Add a page', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend());
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Show as table'));
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(
      find.text('No sub-pages yet. Their properties show here as rows and cards.'),
      findsOneWidget,
    );

    await tester.tap(find.text('Add a page'));
    await tester.pumpAndSettle();

    expect(backend.created, 1);
    expect(shellWorkspace(tester).tabs.currentPath.value, 'Journal/Untitled 1.md');
  });

  testWidgets('deleting a saved view says so with Undo, which puts it back in its place', (
    tester,
  ) async {
    final backend = _projects()
      ..savedViews['Projects.md'] = [
        const SavedFolderView(name: 'All', layout: 'table', filters: [], sorts: []),
        const SavedFolderView(name: 'Backlog', layout: 'list', filters: [], sorts: []),
        const SavedFolderView(name: 'Done', layout: 'table', filters: [], sorts: []),
      ];
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');

    await tester.tap(find.bySemanticsLabel('More for the view Backlog'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('Open the view Backlog'), findsNothing);
    expect(find.text('Deleted the view Backlog.'), findsOneWidget);

    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();
    await tester.pump(saveDelay);
    await tester.pumpAndSettle();
    expect(find.text('Deleted the view Backlog.'), findsNothing);
    expect(find.bySemanticsLabel('Backlog, open view'), findsOneWidget);
    expect([for (final view in backend.viewSaves.last.$2) view.name], ['All', 'Backlog', 'Done']);
  });

  testWidgets('undoing the delete of the only saved view brings it and its filters back', (
    tester,
  ) async {
    const filter = FolderViewFilter(property: 'status', condition: 'is', value: 'active');
    final backend = _projects()
      ..savedViews['Projects.md'] = [
        const SavedFolderView(name: 'Active', layout: 'table', filters: [filter], sorts: []),
      ];
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');

    await tester.tap(find.bySemanticsLabel('More for the view Active'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('Open the view Active'), findsNothing);

    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();
    await tester.pump(saveDelay);
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('Active, open view'), findsOneWidget);
    expect(find.text('Editor spike'), findsNothing);
    expect(backend.viewSaves.last.$2.single.filters.single, filter);
  });

  testWidgets('a date cell opens the date picker, not a text box, and keeps the day picked', (
    tester,
  ) async {
    final backend = _projects();
    backend.properties['Projects/Native app.md']!['date'] = '2026-12-08';
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');
    final fields = find.byType(TextField).evaluate().length;

    await tester.tap(find.bySemanticsLabel(RegExp('^Date of Native app')));
    await tester.pumpAndSettle();
    expect(find.text('Clear'), findsOneWidget);
    expect(find.byType(TextField).evaluate().length, fields);
    await tester.tap(find.text('20'));
    await tester.pumpAndSettle();

    expect(backend.properties['Projects/Native app.md']!['date'], '2026-12-20');
    expect(find.text('Dec 20, 2026'), findsOneWidget);
  });

  testWidgets('a time cell opens the time picker and keeps the time picked', (tester) async {
    final backend = _projects();
    backend.properties['Projects/Native app.md']!['time'] = '09:30';
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');

    await tester.tap(find.bySemanticsLabel(RegExp('^Time of Native app')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('10:30 AM'));
    await tester.pumpAndSettle();

    expect(backend.properties['Projects/Native app.md']!['time'], '10:30');
  });

  testWidgets('a date cell with a day offers Clear, and closing the picker changes nothing', (
    tester,
  ) async {
    final backend = _projects();
    backend.properties['Projects/Native app.md']!['date'] = '2026-12-08';
    await pumpShell(tester, backend: backend);
    await _showAs(tester, 'table');

    await tester.tap(find.bySemanticsLabel(RegExp('^Date of Native app')));
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(backend.propertyEdits, isEmpty);

    await tester.tap(find.bySemanticsLabel(RegExp('^Date of Native app')));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Clear'));
    await tester.tap(find.text('Clear'));
    await tester.pumpAndSettle();
    expect(backend.properties['Projects/Native app.md']!.containsKey('date'), isFalse);
  });

  testWidgets('Esc drops an edit without writing', (tester) async {
    final backend = await pumpShell(tester, backend: _projects());
    await _showAs(tester, 'table');

    await tester.tap(find.bySemanticsLabel(RegExp(r'^Priority of Native app')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, '99');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    expect(backend.propertyEdits, isEmpty);
  });
}
