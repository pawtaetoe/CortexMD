// The ▾ beside New page lists the templates, and a page's menu keeps it as one, so nobody
// needs to know the `templates/` folder rule.
import 'dart:convert';

import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/page/template_dialog.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/views/new_tab_view.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

FakeBackend _withTemplates() {
  final backend = FakeBackend();
  backend.pages['local']!
    ..['templates.md'] = 'templates'
    ..['templates/Meeting.md'] = 'Meeting'
    ..['templates/Daily.md'] = 'Daily';
  return backend;
}

final _arrow = find.bySemanticsLabel('New page from a template');

Finder _inSidebar(Finder finder) => find.descendant(of: find.byType(Sidebar), matching: finder);

Future<void> _openMenu(WidgetTester tester, Finder arrow) async {
  await tester.tap(arrow);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('with no templates there is no arrow', (tester) async {
    await pumpShell(tester);
    expect(_arrow, findsNothing);
  });

  testWidgets('the sidebar’s arrow lists a blank page, then the templates by title', (
    tester,
  ) async {
    await pumpShell(tester, backend: _withTemplates());
    await _openMenu(tester, _inSidebar(_arrow));

    expect(find.text('Blank page'), findsOneWidget);
    expect(find.text('From a template'), findsOneWidget);
    // By title, so Daily comes before Meeting.
    final daily = tester.getTopLeft(find.text('Daily').last).dy;
    final meeting = tester.getTopLeft(find.text('Meeting').last).dy;
    expect(daily, lessThan(meeting));
  });

  testWidgets('choosing a template asks for the new page’s title', (tester) async {
    await pumpShell(tester, backend: _withTemplates());
    await _openMenu(tester, _inSidebar(_arrow));
    await tester.tap(find.text('Meeting').last);
    await tester.pumpAndSettle();

    expect(find.byType(TemplateDialog), findsOneWidget);
    expect(find.text('New from “Meeting”'), findsOneWidget);
  });

  testWidgets('Blank page makes an Untitled page as New page does', (tester) async {
    final backend = await pumpShell(tester, backend: _withTemplates());
    await _openMenu(tester, _inSidebar(_arrow));
    await tester.tap(find.text('Blank page'));
    await tester.pumpAndSettle();

    expect(backend.created, 1);
  });

  testWidgets('a New tab has the arrow too', (tester) async {
    await pumpShell(tester, backend: _withTemplates());
    shellWorkspace(tester).tabs.open(const NewTabTarget());
    await tester.pumpAndSettle();

    final inTab = find.descendant(of: find.byType(NewTabView), matching: _arrow);
    await _openMenu(tester, inTab);
    expect(find.text('Daily'), findsWidgets);
    expect(find.text('Blank page'), findsOneWidget);
  });

  testWidgets('a vault opened read-only has none', (tester) async {
    await pumpShell(tester, backend: _withTemplates()..readOnly = true);
    expect(_arrow, findsNothing);
  });

  testWidgets('Save as template copies the page under a Templates page, keeping its title', (
    tester,
  ) async {
    final backend = await pumpShell(tester);
    await tester.tap(find.bySemanticsLabel('Options for Journal'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save as template'));
    await tester.pumpAndSettle();

    // No Templates page yet, so one is made first.
    expect(backend.namedPages, ['templates.md']);
    expect(backend.pages['local']!.keys, contains('templates/Journal-copy.md'));
    final (path, edits) = backend.propertyEdits.single;
    expect(path, 'templates/Journal-copy.md');
    expect(edits.single.key, 'title');
    expect(jsonDecode(edits.single.valueJson!), 'Journal');
    expect(find.text('Saved Journal as a template. Find it under New page.'), findsOneWidget);
    // It is a template now, so the arrow shows.
    expect(_inSidebar(_arrow), findsOneWidget);
  });

  testWidgets('an existing Templates page is reused', (tester) async {
    final backend = await pumpShell(tester, backend: _withTemplates());
    await tester.tap(find.bySemanticsLabel('Options for Journal'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save as template'));
    await tester.pumpAndSettle();

    expect(backend.namedPages, isEmpty);
    expect(backend.pages['local']!.keys, contains('templates/Journal-copy.md'));
  });

  testWidgets('a template’s own menu doesn’t offer it', (tester) async {
    await pumpShell(tester, backend: _withTemplates());
    await shellWorkspace(tester).openPage('templates/Daily.md', 'Daily');
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();

    expect(find.text('Duplicate'), findsOneWidget);
    expect(find.text('Save as template'), findsNothing);
  });
}
