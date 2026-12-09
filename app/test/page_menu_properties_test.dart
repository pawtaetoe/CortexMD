// The page menu's Properties and Add property (React's PageMenu): the open page's properties,
// each with its value, opening its choices, picker or field under the title; then those it
// can add. A page that isn't open lists none; a page that can't change shows them greyed out.
import 'dart:convert';

import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/page/page_art.dart';
import 'package:cortexmd/src/ui/page/property_bar.dart';
import 'package:cortexmd/src/ui/page/property_fields.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Future<FakeBackend> _openJournal(
  WidgetTester tester,
  Map<String, Object?> properties, {
  FakeBackend? backend,
}) async {
  final fake = (backend ?? FakeBackend())..properties['Journal.md'] = properties;
  await pumpShell(tester, backend: fake);
  await tester.tap(find.descendant(of: find.byType(RowBody), matching: find.text('Journal')));
  await tester.pumpAndSettle();
  return fake;
}

Map<String, Object?> _saved(FakeBackend backend) {
  final saved = backend.savedFrontmatter.last;
  return (jsonDecode(saved.substring(4, saved.length - 5)) as Map).cast<String, Object?>();
}

Future<void> _settle(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 2));
  await tester.pumpAndSettle();
}

Finder get _menu => find.bySemanticsLabel('Menu').last;

Finder _inMenu(String text) => find.descendant(of: _menu, matching: find.text(text));

Future<void> _openMenu(WidgetTester tester) async {
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
}

// The page menu's Add property… list.
Future<void> _openAdd(WidgetTester tester) async {
  await _openMenu(tester);
  await tester.tap(_inMenu('Add property…'));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('lists the open page\'s properties with their values', (tester) async {
    await _openJournal(tester, {
      'status': 'review',
      'tags': ['work', 'home'],
      'date': '2026-12-09',
    });
    await _openMenu(tester);
    expect(_inMenu('Properties'), findsOneWidget);
    expect(_inMenu('Status'), findsOneWidget);
    expect(_inMenu('Review'), findsOneWidget);
    expect(_inMenu('work, home'), findsOneWidget);
    expect(_inMenu('Dec 9, 2026'), findsOneWidget);
    await tester.tap(_inMenu('Add property…'));
    await tester.pumpAndSettle();
    // With a date, End date and Time can be added; End time needs a time.
    expect(_inMenu('Add property'), findsOneWidget);
    expect(_inMenu('End date'), findsOneWidget);
    expect(_inMenu('Time'), findsOneWidget);
    expect(_inMenu('End time'), findsNothing);
    expect(_inMenu('Status'), findsNothing);
  });

  testWidgets('a page with none offers only what it can add', (tester) async {
    await _openJournal(tester, {});
    await _openMenu(tester);
    expect(_inMenu('Properties'), findsNothing);
    await tester.tap(_inMenu('Add property…'));
    await tester.pumpAndSettle();
    for (final label in ['Status', 'Tags', 'Date']) {
      expect(_inMenu(label), findsOneWidget, reason: label);
    }
    expect(_inMenu('End date'), findsNothing);
    expect(_inMenu('Time'), findsNothing);
  });

  testWidgets('Status opens its choices under the title, and one is saved', (tester) async {
    final backend = await _openJournal(tester, {'status': 'review'});
    await _openMenu(tester);
    await tester.tap(_inMenu('Status'));
    await tester.pumpAndSettle();
    for (final label in ['Active', 'Backlog', 'Done', 'Archived']) {
      expect(_inMenu(label), findsOneWidget, reason: label);
    }
    await tester.tap(_inMenu('Done'));
    await _settle(tester);
    expect(_saved(backend)['status'], 'done');
    expect(find.widgetWithText(StatusChip, 'Done'), findsOneWidget);
  });

  testWidgets('Add property: Date adds its row and opens the date picker', (tester) async {
    final backend = await _openJournal(tester, {});
    await _openAdd(tester);
    await tester.tap(_inMenu('Date'));
    await tester.pumpAndSettle();
    expect(find.byType(DatePickerDialog), findsOneWidget);
    await tester.tap(find.text('12'));
    await tester.tap(find.text('OK'));
    await _settle(tester);
    expect(_saved(backend)['date'], matches(RegExp(r'^\d{4}-\d{2}-12$')));
    expect(find.bySemanticsLabel(RegExp('^Date: ')), findsOneWidget);
  });

  testWidgets('a cancelled picker leaves the new row empty, as the bar\'s own Add does', (
    tester,
  ) async {
    await _openJournal(tester, {});
    await _openAdd(tester);
    await tester.tap(_inMenu('Date'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel(RegExp('^Date: empty')), findsOneWidget);
  });

  testWidgets('Add property: Tags puts the keyboard in the new tag field', (tester) async {
    await _openJournal(tester, {});
    await _openAdd(tester);
    await tester.tap(_inMenu('Tags'));
    await tester.pumpAndSettle();
    final field = tester.widget<TextField>(find.widgetWithText(TextField, 'Empty'));
    expect(field.focusNode!.hasFocus, isTrue);
  });

  testWidgets('Tags on a page with tags puts the keyboard in its field', (tester) async {
    await _openJournal(tester, {
      'tags': ['work'],
    });
    await _openMenu(tester);
    await tester.tap(_inMenu('Tags'));
    await tester.pumpAndSettle();
    final field = tester.widget<TextField>(find.widgetWithText(TextField, 'Add tag'));
    expect(field.focusNode!.hasFocus, isTrue);
  });

  testWidgets('a read-only page shows its values greyed out and offers nothing to add', (
    tester,
  ) async {
    final backend = FakeBackend();
    await pumpShell(tester, backend: backend);
    shellWorkspace(tester).vaultReadOnly.value = true;
    backend.properties['Journal.md'] = {'status': 'done'};
    await shellWorkspace(tester).refreshTrees();
    await tester.tap(find.descendant(of: find.byType(RowBody), matching: find.text('Journal')));
    await tester.pumpAndSettle();
    await _openMenu(tester);
    expect(_inMenu('Done'), findsOneWidget);
    expect(_inMenu('Add property…'), findsNothing);
    await tester.tap(_inMenu('Status'));
    await tester.pumpAndSettle();
    // Greyed out: the menu stays and nothing opens.
    expect(_inMenu('Archived'), findsNothing);
  });

  testWidgets('a page that isn\'t open lists none, from its row\'s menu', (tester) async {
    await _openJournal(tester, {'status': 'review'});
    await tester.tap(find.bySemanticsLabel(RegExp('^Options for Reading list')).first);
    await tester.pumpAndSettle();
    expect(_inMenu('Properties'), findsNothing);
    expect(_inMenu('Add property…'), findsNothing);
  });

  testWidgets('the footer names the page\'s type', (tester) async {
    await _openJournal(tester, {'type': 'project'});
    await _openMenu(tester);
    expect(_inMenu('Type: project'), findsOneWidget);
  });

  testWidgets('choosing Status rebuilds the bar and no page body, art or row', (tester) async {
    await _openJournal(tester, {'status': 'review'});
    await _openMenu(tester);

    final counts = BuildCounts()..start();
    await tester.tap(_inMenu('Status'));
    await tester.pumpAndSettle();
    await tester.tap(_inMenu('Done'));
    await tester.pumpAndSettle();
    counts.stop();

    expect(counts.of(PropertyBar), 1);
    expect(counts.of(PageBody), 0);
    expect(counts.of(PageArt), 0);
    expect(counts.of(RowBody), 0);
    expect(counts.of(Sidebar), 0);
  });
}
