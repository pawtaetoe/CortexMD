// A page's emoji on its tab (the React app's TabStrip), and that a new emoji rebuilds only
// that page's tab.
import 'package:cortexmd/src/rust/api/tree.dart';
import 'package:cortexmd/src/state/page_actions.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Finder _onTabs(Finder finder) => find.descendant(of: find.byType(TabStrip), matching: finder);

void main() {
  testWidgets('a page’s tab shows its emoji, else the page icon', (tester) async {
    await pumpShell(tester, backend: _WithIcons({'Journal.md': '📓'}));
    final workspace = shellWorkspace(tester);
    await workspace.openPage('Journal.md', 'Journal');
    await workspace.openInNewTab('Reading list.md', 'Reading list');
    await tester.pumpAndSettle();

    expect(_onTabs(find.text('📓')), findsOneWidget);
    expect(_onTabs(find.byIcon(Icons.description_outlined)), findsOneWidget);
  });

  testWidgets('a new emoji rebuilds only that page’s tab', (tester) async {
    final fake = _WithIcons({'Journal.md': '📓'});
    await pumpShell(tester, backend: fake);
    final workspace = shellWorkspace(tester);
    await workspace.openPage('Journal.md', 'Journal');
    await workspace.openInNewTab('Reading list.md', 'Reading list');
    await tester.pumpAndSettle();

    final counts = BuildCounts()..start();
    fake.icons['Reading list.md'] = '📚';
    await workspace.refreshTrees();
    await tester.pumpAndSettle();
    counts.stop();

    expect(_onTabs(find.text('📚')), findsOneWidget);
    expect(counts.of(TabFace), 1);
    expect(counts.of(TabChip), 0);
    expect(counts.of(TabStrip), 0);
  });
}

// Pages with emoji, by path; tests change them and read the trees again.
class _WithIcons extends FakeBackend {
  _WithIcons(this.icons);

  final Map<String, String> icons;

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
            TreeRow(
              key: each.key,
              path: each.path,
              title: each.title,
              depth: each.depth,
              descendants: each.descendants,
              icon: icons[each.path] ?? each.icon,
            ),
        ],
      ),
  ];
}
