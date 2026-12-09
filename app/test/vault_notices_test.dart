// The vault's notices (React's App notices): the fallback vault with Choose folder…, a
// network drive dismissed for good, pages renamed or left out, and a space taken away.
import 'dart:convert';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/vaults.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/vault_notice_stack.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Workspace _workspace(WidgetTester tester) => tester.widget<Shell>(find.byType(Shell)).workspace;

void main() {
  testWidgets('a fallback vault says why and offers Choose folder…', (tester) async {
    final backend = FakeBackend()
      ..fallback = const FallbackVault(name: 'Work', reason: 'The folder isn’t there anymore.');
    await pumpShell(tester, backend: backend);
    expect(
      find.text(
        'Couldn’t open “Work”, so CortexMD opened “vault” instead. The folder isn’t there anymore.',
      ),
      findsOneWidget,
    );
    _workspace(tester).pickFolder = () async => null;
    await tester.tap(find.text('Choose folder…'));
    await tester.pumpAndSettle();
    expect(find.text('Open another folder…'), findsOneWidget);
  });

  testWidgets('the network notice is dismissed for good on this device', (tester) async {
    final backend = FakeBackend()..network = true;
    await pumpShell(tester, backend: backend);
    expect(find.textContaining('is on a network drive'), findsOneWidget);

    final counts = BuildCounts()..start();
    await tester.tap(find.text('Dismiss'));
    await tester.pumpAndSettle();
    expect(find.textContaining('is on a network drive'), findsNothing);
    expect(counts.of(VaultNoticeStack), 0);
    expect(counts.of(Sidebar), 0);
    expect(backend.device.read('networkNotice:/vault'), true);
  });

  testWidgets('renamed and left-out pages are listed once, five then how many more', (
    tester,
  ) async {
    final backend = FakeBackend()
      ..renamed = [
        for (var at = 0; at < 7; at++)
          RenamedPage(from: 'a:$at.md', to: 'a $at.md', linksUpdated: true),
      ]
      ..keptNames = [const KeptName(path: 'Locked.md', reason: 'inUse')];
    await pumpShell(tester, backend: backend);
    expect(
      find.textContaining('7 pages were renamed because some systems don’t allow their old names.'),
      findsOneWidget,
    );
    expect(find.text('and 2 more'), findsOneWidget);
    expect(find.text('Locked: open in another app'), findsOneWidget);
    await tester.tap(find.text('Dismiss'));
    await tester.pumpAndSettle();
    expect(find.text('and 2 more'), findsNothing);
  });

  testWidgets('a space taken away says so, with its kept edits, without redrawing the sidebar', (
    tester,
  ) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    backend.pages['server']!
      ..['server:orphaned.md'] = 'orphaned'
      ..['server:orphaned/team.md'] = 'team'
      ..['server:orphaned/team/Plans.md'] = 'Plans';
    await _workspace(tester).refreshTrees();
    await tester.pumpAndSettle();

    final counts = BuildCounts()..start();
    backend.eventSink.add(
      AppEvent(
        name: 'space-removed',
        payload: jsonEncode({'slug': 'team', 'name': 'Team', 'kept': 2}),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.text(
        'You no longer have access to “Team”. Your unsynced edits are in orphaned/team, in your Server pages.',
      ),
      findsOneWidget,
    );
    expect(counts.of(Sidebar), 0);
    expect(counts.of(VaultNoticeStack), 0);

    await tester.tap(find.text('Open orphaned/team'));
    await tester.pumpAndSettle();
    expect(_workspace(tester).tabs.currentPath.value, 'server:orphaned/team/Plans.md');
  });
}
