// The New tab page (docs/03 §4 item 10): New page, how to search, and the recent pages with
// their icons and places, opened by click, keyboard or into a new tab.
import 'package:cortexmd/src/rust/api/tree.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:cortexmd/src/ui/views/new_tab_view.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Finder _recent(String text) =>
    find.descendant(of: find.byType(RecentList), matching: find.text(text));

// Opens each page in turn, then a New tab.
Future<void> _visit(WidgetTester tester, List<(String, String)> pages) async {
  final workspace = shellWorkspace(tester);
  for (final (path, title) in pages) {
    await workspace.openPage(path, title);
  }
  workspace.tabs.open(const NewTabTarget());
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('with nothing opened yet it says recent pages show here', (tester) async {
    await pumpShell(tester);
    expect(find.text('Pages you open show here.'), findsOneWidget);
    expect(find.text('New page'), findsWidgets);
  });

  testWidgets('lists recent pages newest first, with where each lives', (tester) async {
    await pumpShell(tester);
    await _visit(tester, [('Journal.md', 'Journal'), ('Projects/Native app.md', 'Native app')]);
    final titles = [
      for (final text in tester.widgetList<Text>(
        find.descendant(of: find.byType(RecentList), matching: find.byType(Text)),
      ))
        text.data,
    ];
    expect(titles, ['Recent', 'Native app', 'Projects', 'Journal']);
    expect(find.text('Pages you open show here.'), findsNothing);
  });

  testWidgets('shows a page’s emoji, else the page icon', (tester) async {
    final fake = _WithIcon();
    await pumpShell(tester, backend: fake);
    await _visit(tester, [('Journal.md', 'Journal'), ('Reading list.md', 'Reading list')]);
    expect(find.descendant(of: find.byType(RecentList), matching: find.text('📓')), findsOneWidget);
    expect(
      find.descendant(of: find.byType(RecentList), matching: find.byIcon(AppIcons.page)),
      findsOneWidget,
    );
  });

  testWidgets('a click opens the page in this tab', (tester) async {
    await pumpShell(tester);
    await _visit(tester, [('Journal.md', 'Journal')]);
    final tabs = shellWorkspace(tester).tabs;
    final before = tabs.tabs.value.length;
    await tester.tap(_recent('Journal'));
    await tester.pumpAndSettle();
    expect(tabs.tabs.value, hasLength(before));
    expect(tabs.current.value, const PageTarget('Journal.md', 'Journal'));
  });

  testWidgets('a middle-click opens it in a tab behind', (tester) async {
    await pumpShell(tester);
    await _visit(tester, [('Journal.md', 'Journal')]);
    await tester.tap(_recent('Journal'), buttons: kMiddleMouseButton);
    await tester.pumpAndSettle();
    final tabs = shellWorkspace(tester).tabs;
    expect(tabs.current.value, const NewTabTarget());
    expect(tabs.tabs.value.last.target.value, const PageTarget('Journal.md', 'Journal'));
  });

  testWidgets('↓ and ↑ step through the pages and Enter opens one', (tester) async {
    await pumpShell(tester);
    await _visit(tester, [('Journal.md', 'Journal'), ('Reading list.md', 'Reading list')]);
    Focus.of(tester.element(_recent('Reading list'))).requestFocus();
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(shellWorkspace(tester).tabs.current.value, const PageTarget('Journal.md', 'Journal'));
  });

  testWidgets('has no page title, and its search box opens the palette', (tester) async {
    await pumpShell(tester);
    final view = find.byType(NewTabView);
    expect(find.descendant(of: view, matching: find.text('New tab')), findsNothing);
    await tester.tap(find.descendant(of: view, matching: find.text('Search pages')));
    await tester.pumpAndSettle();
    expect(shellWorkspace(tester).palette.open.value, isTrue);
  });

  testWidgets('New page makes a page and opens it here', (tester) async {
    final fake = await pumpShell(tester);
    await tester.tap(find.descendant(of: find.byType(NewTabView), matching: find.text('New page')));
    await tester.pumpAndSettle();
    expect(fake.created, 1);
    expect(shellWorkspace(tester).tabs.tabs.value, hasLength(1));
    expect(shellWorkspace(tester).tabs.currentPath.value, 'Untitled 1.md');
  });

  testWidgets('a page binned elsewhere drops out of the list', (tester) async {
    final fake = await pumpShell(tester);
    await _visit(tester, [('Journal.md', 'Journal'), ('Reading list.md', 'Reading list')]);
    await fake.binPage('Journal.md');
    await shellWorkspace(tester).refreshTrees();
    await tester.pumpAndSettle();
    expect(_recent('Journal'), findsNothing);
    expect(_recent('Reading list'), findsOneWidget);
  });

  testWidgets('a page opened elsewhere rebuilds only the recent rows', (tester) async {
    await pumpShell(tester);
    await _visit(tester, [('Journal.md', 'Journal')]);
    final counts = BuildCounts()..start();
    shellWorkspace(tester).recents.opened('Reading list.md', 'Reading list');
    await tester.pumpAndSettle();
    counts.stop();
    // The two rows listed now, and nothing around them.
    expect(counts.of(RecentRow), 2);
    expect(counts.of(RecentList), 0);
    expect(counts.of(NewTabView), 0);
    expect(counts.of(MainArea), 0);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(TabFace), 0);
  });
}

// Journal has an emoji.
class _WithIcon extends FakeBackend {
  @override
  Future<List<SideTree>> pageTrees() async => [
    for (final side in await super.pageTrees())
      SideTree(
        id: side.id,
        kind: side.kind,
        name: side.name,
        archived: side.archived,
        writable: side.writable,
        rows: [
          for (final each in side.rows)
            each.path == 'Journal.md'
                ? TreeRow(
                    key: each.key,
                    path: each.path,
                    title: each.title,
                    depth: each.depth,
                    descendants: each.descendants,
                    icon: '📓',
                  )
                : each,
        ],
      ),
  ];
}
