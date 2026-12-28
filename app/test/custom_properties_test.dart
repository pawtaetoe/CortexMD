// A page's own properties for its sub-pages: made from the property bar or the Table's "+",
// each type edited in the bar, shown as a Table column, grouped on the board, filtered and
// sorted by, renamed and deleted with Undo.
import 'dart:convert';

import 'package:cortexmd/src/folder/property_types.dart';
import 'package:cortexmd/src/rust/api/saved_views.dart';
import 'package:cortexmd/src/state/property_schema.dart';
import 'package:cortexmd/src/ui/folder/folder_board.dart';
import 'package:cortexmd/src/ui/kit/app_date_picker.dart';
import 'package:cortexmd/src/ui/page/property_fields.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

// Projects' two sub-pages, and Stage, a select Projects defines.
FakeBackend _projects() => FakeBackend()
  ..properties['Projects/Native app.md'] = {'status': 'active', 'stage': 'Build'}
  ..properties['Projects/Editor spike.md'] = {'status': 'backlog', 'stage': 'Idea'}
  ..propertyDefs['Projects.md'] = [
    definition('stage', PropertyType.select, ['Idea', 'Build', 'Ship']),
  ];

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Future<void> _settle(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 2));
  await tester.pumpAndSettle();
}

// The text field labelled `label`.
Finder _field(String label) => find.descendant(
  of: find.byWidgetPredicate((widget) => widget is Semantics && widget.properties.label == label),
  matching: find.byType(TextField),
);

Map<String, Object?> _saved(FakeBackend backend) {
  final saved = backend.savedFrontmatter.last;
  return (jsonDecode(saved.substring(4, saved.length - 5)) as Map).cast<String, Object?>();
}

Future<void> _openNativeApp(WidgetTester tester) async {
  await shellWorkspace(tester).openPage('Projects/Native app.md', 'Native app');
  await tester.pumpAndSettle();
}

Future<void> _showAs(WidgetTester tester, String view) async {
  await tester.tap(find.text('Projects'));
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Show as $view'));
  await tester.pumpAndSettle();
  await tester.sendKeyEvent(LogicalKeyboardKey.escape);
  await tester.pumpAndSettle();
}

// Fills in the new property panel: its name, its type, and any choices.
Future<void> _makeProperty(
  WidgetTester tester,
  String name,
  PropertyType type, [
  List<String> choices = const [],
]) async {
  await tester.enterText(_field('Name'), name);
  await _tap(tester, find.bySemanticsLabel(RegExp('^Type: ')));
  await _tap(tester, find.text(type.label).last);
  for (final (at, choice) in choices.indexed) {
    await _tap(tester, find.text('Add a choice'));
    await tester.enterText(_field('Choice ${at + 1}'), choice);
  }
  await _tap(tester, find.text('Add property'));
}

Future<void> _newFromBar(WidgetTester tester) async {
  await _tap(tester, find.bySemanticsLabel(RegExp('^Add a property')));
  await _tap(tester, find.text('New property…'));
}

void main() {
  group('property types', () {
    test('a name is checked by the backend, beside the other names', () {
      final backend = FakeBackend();
      final schema = PropertySchema(backend, 'Projects.md');
      expect(schema.propertyNameProblem('Status', const []), contains('already has'));
      expect(schema.propertyNameProblem('effort', const ['Effort']), isNotNull);
      expect(schema.propertyNameProblem('Owner', const ['Effort']), isNull);
      schema.dispose();
    });

    test('a number reads as an int or a decimal, else not at all', () {
      expect(numberOf('3'), 3);
      expect(numberOf('2.5'), 2.5);
      expect(numberOf('three'), isNull);
    });
  });

  group('the property bar', () {
    testWidgets('a top-level page offers no new property', (tester) async {
      await pumpShell(tester, backend: _projects());
      await shellWorkspace(tester).openPage('Journal.md', 'Journal');
      await tester.pumpAndSettle();
      await _tap(tester, find.bySemanticsLabel(RegExp('^Add a property')));
      expect(find.text('New property…'), findsNothing);
    });

    testWidgets('a sub-page shows its parent’s property and changes it from the choices', (
      tester,
    ) async {
      final backend = await pumpShell(tester, backend: _projects());
      await _openNativeApp(tester);
      expect(find.text('stage'), findsOneWidget);
      expect(find.widgetWithText(TagChip, 'Build'), findsOneWidget);

      await _tap(tester, find.bySemanticsLabel(RegExp(r'^stage: Build\. Change')));
      await _tap(tester, find.text('Ship').last);
      await _settle(tester);
      expect(_saved(backend)['stage'], 'Ship');
    });

    for (final (type, choices) in [
      (PropertyType.text, const <String>[]),
      (PropertyType.number, const <String>[]),
      (PropertyType.url, const <String>[]),
      (PropertyType.select, ['Low', 'High']),
      (PropertyType.multiSelect, ['Low', 'High']),
      (PropertyType.date, const <String>[]),
      (PropertyType.checkbox, const <String>[]),
    ]) {
      testWidgets('New property… makes a ${type.label} and opens its value at once', (
        tester,
      ) async {
        final backend = await pumpShell(tester, backend: _projects());
        await _openNativeApp(tester);
        await _newFromBar(tester);
        await _makeProperty(tester, 'Effort', type, choices);

        final defined = backend.propertyDefs['Projects.md']!.last;
        expect(defined.name, 'Effort');
        expect(defined.kind, type.stored);
        expect(defined.choices, choices);
        switch (type) {
          case PropertyType.text || PropertyType.url:
            await tester.enterText(_field('Effort'), 'a lot');
            await tester.testTextInput.receiveAction(TextInputAction.done);
            await _settle(tester);
            expect(_saved(backend)['Effort'], 'a lot');
          case PropertyType.number:
            await tester.enterText(_field('Effort'), 'lots');
            await tester.testTextInput.receiveAction(TextInputAction.done);
            await tester.pumpAndSettle();
            expect(find.text('“lots” isn’t a number.'), findsOneWidget);
            await tester.enterText(_field('Effort'), '3');
            await tester.testTextInput.receiveAction(TextInputAction.done);
            await _settle(tester);
            expect(_saved(backend)['Effort'], 3);
          case PropertyType.select:
            await _tap(tester, find.text('High').last);
            await _settle(tester);
            expect(_saved(backend)['Effort'], 'High');
          case PropertyType.multiSelect:
            await _tap(tester, find.text('High').last);
            await _settle(tester);
            expect(_saved(backend)['Effort'], ['High']);
          case PropertyType.date:
            expect(find.byType(AppDatePicker), findsOneWidget);
          case PropertyType.checkbox:
            await _settle(tester);
            expect(_saved(backend)['Effort'], false);
        }
      });
    }

    testWidgets('a name the app uses is refused in the panel', (tester) async {
      final backend = await pumpShell(tester, backend: _projects());
      await _openNativeApp(tester);
      await _newFromBar(tester);
      await tester.enterText(_field('Name'), 'Tags');
      await _tap(tester, find.text('Add property'));
      expect(find.textContaining('already has a property'), findsOneWidget);
      expect(backend.propertyDefs['Projects.md']!.length, 1);
    });

    testDesktop('the name’s menu opens under the name', (tester) async {
      await pumpShell(tester, backend: _projects());
      await _openNativeApp(tester);
      final name = find.bySemanticsLabel('Property stage');
      await _tap(tester, name);
      final menu = tester.getRect(find.bySemanticsLabel('Menu'));
      expect(menu.left, moreOrLessEquals(tester.getRect(name).left, epsilon: 1));
      expect(menu.top - tester.getRect(name).bottom, inInclusiveRange(0, 8));
    });

    testWidgets('renaming from the name’s menu renames it on the pages', (tester) async {
      final backend = await pumpShell(tester, backend: _projects());
      await _openNativeApp(tester);
      await _tap(tester, find.bySemanticsLabel('Property stage'));
      await _tap(tester, find.text('Edit property…'));
      await tester.enterText(_field('Name'), 'Phase');
      await _tap(tester, find.text('Save'));

      expect(backend.propertyDefs['Projects.md']!.single.name, 'Phase');
      expect(backend.properties['Projects/Editor spike.md']!['Phase'], 'Idea');
      expect(backend.properties['Projects/Editor spike.md']!.containsKey('stage'), isFalse);
    });
  });

  group('folder views', () {
    testWidgets('the Table shows it as a column, and its cell picks from the choices', (
      tester,
    ) async {
      final backend = await pumpShell(tester, backend: _projects());
      await _showAs(tester, 'table');
      expect(find.text('Stage'), findsOneWidget);
      expect(find.text('Idea'), findsOneWidget);

      await _tap(tester, find.bySemanticsLabel(RegExp(r'^Stage of Editor spike: Idea')));
      await _tap(tester, find.text('Ship').last);
      await _settle(tester);
      expect(backend.properties['Projects/Editor spike.md']!['stage'], 'Ship');
    });

    testWidgets('the Table’s + adds a column before any page has it', (tester) async {
      final backend = await pumpShell(tester, backend: _projects());
      await _showAs(tester, 'table');
      await _tap(tester, find.bySemanticsLabel('Add a property'));
      await _makeProperty(tester, 'effort', PropertyType.number);
      await _settle(tester);
      expect(backend.propertyDefs['Projects.md']!.last.name, 'effort');
      expect(find.text('Effort'), findsOneWidget);
    });

    testWidgets('a select sorts in its choices’ order, not by name', (tester) async {
      final backend = _projects()
        ..properties['Projects/Native app.md']!['stage'] = 'Idea'
        ..properties['Projects/Editor spike.md']!['stage'] = 'Ship';
      await pumpShell(tester, backend: backend);
      await _showAs(tester, 'table');
      double top(String title) => tester.getTopLeft(find.text(title).last).dy;

      await _tap(tester, find.bySemanticsLabel('More for the property Stage'));
      await _tap(tester, find.text('Sort descending'));
      expect(top('Editor spike'), lessThan(top('Native app')));
      await _tap(tester, find.bySemanticsLabel('More for the property Stage'));
      await _tap(tester, find.text('Sort ascending'));
      expect(top('Native app'), lessThan(top('Editor spike')));
    });

    testWidgets('a filter on a select picks from its choices', (tester) async {
      await pumpShell(tester, backend: _projects());
      await _showAs(tester, 'table');
      await _tap(tester, find.text('Filter'));
      await _tap(tester, find.text('Add a filter'));
      await _tap(tester, find.bySemanticsLabel(RegExp(r'^Property: ')));
      await _tap(tester, find.text('Stage').last);
      await _tap(tester, find.bySemanticsLabel(RegExp(r'^Value: ')));
      expect(find.text('Ship'), findsWidgets);
      await _tap(tester, find.text('Build').last);
      await _tap(tester, find.bySemanticsLabel('Close').last);
      expect(find.text('Editor spike'), findsNothing);
      expect(find.text('Native app'), findsWidgets);
    });

    testWidgets('a filter given another property drops its value, and offers only what suits it', (
      tester,
    ) async {
      final backend = _projects()
        ..propertyDefs['Projects.md'] = [
          definition('owner', PropertyType.text),
          definition('effort', PropertyType.number),
          definition('urgent', PropertyType.checkbox),
        ]
        ..savedViews['Projects.md'] = [
          const SavedFolderView(
            name: 'All',
            layout: 'table',
            filters: [FolderViewFilter(property: 'status', condition: 'is', value: 'done')],
            sorts: [],
          ),
        ];
      await pumpShell(tester, backend: backend);
      await _showAs(tester, 'table');
      await _tap(tester, find.text('Filter (1)'));
      FolderViewFilter saved() => backend.savedViews['Projects.md']!.single.filters.single;

      await _tap(tester, find.bySemanticsLabel('Property: Status. Change'));
      await _tap(tester, find.text('Owner').last);
      await _settle(tester);
      expect(saved().property, 'owner');
      expect(saved().condition, 'is');
      expect(saved().value, isNull);

      await _tap(tester, find.bySemanticsLabel('Property: Owner. Change'));
      await _tap(tester, find.text('Effort').last);
      await _tap(tester, find.bySemanticsLabel('Condition: is. Change'));
      expect(find.text('is not empty'), findsOneWidget);
      for (final other in ['contains', 'is before', 'is after', 'is checked', 'is not checked']) {
        expect(find.text(other), findsNothing, reason: other);
      }
      await _tap(tester, find.text('is not'));

      // A checkbox has no "is not", so it takes its first condition.
      await _tap(tester, find.bySemanticsLabel('Property: Effort. Change'));
      await _tap(tester, find.text('Urgent').last);
      await _settle(tester);
      expect(saved().condition, 'checked');
      expect(find.widgetWithText(TextField, 'Value'), findsNothing);
    });

    testWidgets('choosing the same property again keeps the filter as it is', (tester) async {
      final backend = _projects()
        ..savedViews['Projects.md'] = [
          const SavedFolderView(
            name: 'All',
            layout: 'table',
            filters: [FolderViewFilter(property: 'status', condition: 'is', value: 'active')],
            sorts: [],
          ),
        ];
      await pumpShell(tester, backend: backend);
      await _showAs(tester, 'table');
      await _tap(tester, find.text('Filter (1)'));
      await _tap(tester, find.bySemanticsLabel('Property: Status. Change'));
      await _tap(tester, find.text('Status').last);
      expect(find.bySemanticsLabel('Value: Active. Change'), findsOneWidget);
    });

    testWidgets('a saved condition its property no longer has still shows and works', (
      tester,
    ) async {
      final backend = _projects()
        ..savedViews['Projects.md'] = [
          const SavedFolderView(
            name: 'All',
            layout: 'table',
            filters: [FolderViewFilter(property: 'stage', condition: 'contains', value: 'Bui')],
            sorts: [],
          ),
        ];
      await pumpShell(tester, backend: backend);
      await _showAs(tester, 'table');
      expect(find.text('Editor spike'), findsNothing);
      await _tap(tester, find.text('Filter (1)'));
      expect(find.bySemanticsLabel('Condition: contains. Change'), findsOneWidget);
      expect(find.widgetWithText(TextField, 'Bui'), findsOneWidget);
    });

    testWidgets('the board groups by a select, every choice a column', (tester) async {
      final backend = _projects()
        ..savedViews['Projects.md'] = [
          const SavedFolderView(
            name: 'Stages',
            layout: 'kanban',
            filters: [],
            sorts: [],
            group: 'stage',
          ),
        ];
      await pumpShell(tester, backend: backend);
      await _showAs(tester, 'kanban');
      expect(find.byType(FolderBoard), findsOneWidget);
      double left(String text) => tester.getTopLeft(find.text(text).first).dx;
      for (final choice in ['Idea', 'Build', 'Ship']) {
        expect(find.text(choice), findsWidgets, reason: choice);
      }
      expect(left('Idea'), lessThan(left('Build')));
      expect(left('Build'), lessThan(left('Ship')));
      expect(left('Editor spike'), lessThan(left('Native app')));
    });

    testWidgets('deleting from the header takes it from every page, and Undo brings it back', (
      tester,
    ) async {
      final backend = await pumpShell(tester, backend: _projects());
      await _showAs(tester, 'table');
      await _tap(tester, find.bySemanticsLabel('More for the property Stage'));
      // It says how far it reaches before it is pressed.
      expect(find.text('From every sub-page of Projects'), findsOneWidget);
      await _tap(tester, find.text('Delete property'));
      await tester.pumpAndSettle();
      expect(backend.propertyDefs['Projects.md'], isEmpty);
      expect(backend.properties['Projects/Native app.md']!.containsKey('stage'), isFalse);
      expect(find.text('Deleted stage from every sub-page of Projects.'), findsOneWidget);

      await _tap(tester, find.text('Undo'));
      expect(backend.propertyDefs['Projects.md']!.single.name, 'stage');
      expect(backend.properties['Projects/Native app.md']!['stage'], 'Build');
    });
  });
}
