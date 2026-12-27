// Read-only pages (docs/03, Read-Only Vaults; the React app's banners and PageMenu footer): a
// vault made by a newer CortexMD, a space the user only views or that is archived, and the
// page menu's footer saying why, when the page last changed and how long it is.
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/page/read_only_banner.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Finder _row(String title) => find.descendant(of: find.byType(RowBody), matching: find.text(title));

Future<void> _open(WidgetTester tester, String title) async {
  await tester.tap(_row(title));
  await tester.pumpAndSettle();
}

Future<void> _pageMenu(WidgetTester tester) async {
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
}

Finder _note(String text) =>
    find.descendant(of: find.byType(MenuNoteRows), matching: find.textContaining(text));

EditableText _title(WidgetTester tester, String title) => tester.widget<EditableText>(
  find.byWidgetPredicate((widget) => widget is EditableText && widget.controller.text == title),
);

FakeBackend _withSpace({required String role, bool archived = false}) => FakeBackend(paired: true)
  ..spaceList.add(
    SpaceInfo(
      slug: 'team',
      name: 'Team',
      role: role,
      agents: 'read_write',
      archived: archived,
      members: 2,
      repos: const [],
    ),
  )
  ..pages['space:team'] = {'space:team:Plans.md': 'Plans'};

void main() {
  testWidgets('a vault from a newer CortexMD says so above every view and takes no changes', (
    tester,
  ) async {
    await pumpShell(tester, backend: FakeBackend()..readOnly = true);
    expect(find.byType(ReadOnlyBanner), findsOneWidget);
    expect(find.textContaining('A newer version of CortexMD made these notes'), findsOneWidget);

    await _open(tester, 'Journal');
    expect(find.byType(ReadOnlyBanner), findsOneWidget);
    expect(_title(tester, 'Journal').readOnly, isTrue);
    // Nothing on Local can be made, moved or binned.
    expect(find.bySemanticsLabel('Collapse all pages'), findsNothing);
    await _pageMenu(tester);
    expect(find.text('Move to Bin'), findsNothing);
    expect(find.text('Rename'), findsNothing);
    expect(
      _note('These notes were made by a newer version of CortexMD, so they’re open'),
      findsOneWidget,
    );

    await tester.tapAt(const Offset(800, 880));
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(of: find.byType(Sidebar), matching: find.text('Settings')));
    await tester.pumpAndSettle();
    expect(find.byType(ReadOnlyBanner), findsOneWidget);
  });

  testWidgets('an open page picks up being made read-only, and back, without reopening', (
    tester,
  ) async {
    final backend = await pumpShell(tester, backend: _withSpace(role: 'editor'));
    final workspace = tester.widget<Shell>(find.byType(Shell)).workspace;
    await _open(tester, 'Plans');
    expect(find.byType(ReadOnlyBanner), findsNothing);
    expect(_title(tester, 'Plans').readOnly, isFalse);

    // Read again with nothing changed: the page stays as it is.
    var counts = BuildCounts()..start();
    await workspace.refreshTrees();
    await tester.pumpAndSettle();
    expect(counts.of(PageBody), 0);

    backend.spaceList[0] = const SpaceInfo(
      slug: 'team',
      name: 'Team',
      role: 'viewer',
      agents: 'read_write',
      archived: false,
      members: 2,
      repos: [],
    );
    backend.rights['space:team:Plans.md'] = const PageRights(
      access: EditAccess.read,
      startsThreads: false,
    );
    counts = BuildCounts()..start();
    await workspace.refreshTrees();
    await tester.pumpAndSettle();
    expect(find.textContaining('You’re a viewer in “Team”'), findsOneWidget);
    expect(_title(tester, 'Plans').readOnly, isTrue);
    expect(counts.of(PageBody), 1);

    backend.spaceList[0] = _withSpace(role: 'editor').spaceList.single;
    backend.rights.remove('space:team:Plans.md');
    await workspace.refreshTrees();
    await tester.pumpAndSettle();
    expect(find.byType(ReadOnlyBanner), findsNothing);
    expect(_title(tester, 'Plans').readOnly, isFalse);
  });

  testWidgets('a vault of this version shows no banner and the page takes edits', (tester) async {
    await pumpShell(tester);
    await _open(tester, 'Journal');
    expect(find.byType(ReadOnlyBanner), findsNothing);
    expect(_title(tester, 'Journal').readOnly, isFalse);
  });

  testWidgets('a viewer’s space page says why it can’t change', (tester) async {
    await pumpShell(tester, backend: _withSpace(role: 'viewer'));
    await _open(tester, 'Plans');
    final words = 'You’re a viewer in “Team”, so you can read its pages but not change them.';
    expect(find.text('Read-only. $words', findRichText: true), findsOneWidget);
    await _pageMenu(tester);
    expect(_note(words), findsOneWidget);
  });

  testWidgets('an archived space’s page says it is archived', (tester) async {
    await pumpShell(tester, backend: _withSpace(role: 'owner', archived: true));
    await _open(tester, 'Plans');
    expect(
      find.textContaining('“Team” is archived, so its pages can be read', findRichText: true),
      findsOneWidget,
    );
  });

  testWidgets('an editor’s space page has no banner', (tester) async {
    await pumpShell(tester, backend: _withSpace(role: 'editor'));
    await _open(tester, 'Plans');
    expect(find.byType(ReadOnlyBanner), findsNothing);
  });

  testWidgets('the page menu ends with when the page last changed and its word count', (
    tester,
  ) async {
    await pumpShell(tester);
    await _open(tester, 'Journal');
    await _pageMenu(tester);
    expect(_note('Last edited'), findsOneWidget);
    expect(_note('3 words'), findsOneWidget);
    // A writable page gives no reason.
    expect(_note('read-only'), findsNothing);
  });

  testWidgets('the banner is outside the page, so opening another redraws only the page', (
    tester,
  ) async {
    await pumpShell(tester, backend: FakeBackend()..readOnly = true);
    await _open(tester, 'Journal');
    final counts = BuildCounts()..start();
    await _open(tester, 'Reading list');
    expect(counts.of(VaultReadOnlyBanner), 0);
    expect(counts.of(ReadOnlyBanner), 0);
    expect(counts.of(MainArea), 0);
  });
}
