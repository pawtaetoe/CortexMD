// The vault's notices (React's App notices): the fallback vault with Try again and Choose
// folder…, a network drive dismissed for good, pages renamed or left out, and a space taken
// away.
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/vaults.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/vault_notice_stack.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Workspace _workspace(WidgetTester tester) => tester.widget<Shell>(find.byType(Shell)).workspace;

const _summary =
    'Couldn’t open “Work”, so CortexMD opened “vault” instead. The folder isn’t there anymore.';

FakeBackend _fellBack() =>
    FakeBackend()
      ..fallback = const FallbackVault(name: 'Work', reason: 'The folder isn’t there anymore.');

void main() {
  testWidgets('a fallback vault says why and offers Try again, then Choose folder…', (
    tester,
  ) async {
    await pumpShell(tester, backend: _fellBack());
    expect(find.text(_summary), findsOneWidget);
    final retry = tester.getTopLeft(find.text('Try again'));
    final choose = tester.getTopLeft(find.text('Choose folder…'));
    expect(retry.dx < choose.dx || retry.dy < choose.dy, isTrue);
    _workspace(tester).pickFolder = () async => null;
    await tester.tap(find.text('Choose folder…'));
    await tester.pumpAndSettle();
    expect(find.text('Open another folder…'), findsOneWidget);
  });

  testWidgets('Try again opens the saved folder and the notice goes', (tester) async {
    final backend = await pumpShell(tester, backend: _fellBack());
    final before = _workspace(tester);
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(backend.vaultsOpened, ['reopened']);
    expect(identical(_workspace(tester), before), isFalse);
    expect(find.text(_summary), findsNothing);
    expect(find.text('Try again'), findsNothing);
  });

  testWidgets('a failed Try again keeps the notice with the new reason', (tester) async {
    const still =
        'Still couldn’t open “Work”. The folder is missing. If it’s on a drive that isn’t '
        'connected, connect it and try again.';
    final backend = await pumpShell(tester, backend: _fellBack());
    backend.vaultFailures.add(const BridgeError(code: 'NOT_FOUND', message: still));
    final before = _workspace(tester);
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(backend.vaultsOpened, isEmpty);
    expect(identical(_workspace(tester), before), isTrue);
    expect(find.text(still), findsOneWidget);
    expect(find.text(_summary), findsNothing);
    expect(find.text('Try again'), findsOneWidget);
    expect(FocusManager.instance.primaryFocus?.debugLabel, 'Try again');
  });

  testWidgets('a second Try again while the first opens does nothing', (tester) async {
    final backend = await pumpShell(tester, backend: _fellBack());
    final gate = backend.reopening = Completer<void>();
    await tester.tap(find.text('Try again'));
    await tester.pump();
    expect(find.text('Opening “Work”…'), findsOneWidget);
    // The button, as its spinner covers the hidden words while busy.
    await tester.tap(find.widgetWithText(Pressable, 'Try again'));
    await tester.pump();
    gate.complete();
    await tester.pumpAndSettle();
    expect(backend.vaultsOpened, ['reopened']);
  });

  testWidgets('with no fallback there is no Try again', (tester) async {
    await pumpShell(tester);
    expect(find.text('Try again'), findsNothing);
    expect(find.text('Choose folder…'), findsNothing);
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

  testWidgets('a page whose name ends in .MD is left out with a reason to rename it', (
    tester,
  ) async {
    final backend = FakeBackend()
      ..keptNames = [
        const KeptName(path: 'README.MD', reason: 'miscasedExtension'),
        const KeptName(path: 'Locked.md', reason: 'inUse'),
      ];
    await pumpShell(tester, backend: backend);
    expect(
      find.text(
        'A page is left out because its name ends in .md with capital letters. Rename it to '
        'end in a lowercase .md to open it. A page keeps a name some systems don’t allow, for '
        'the reason beside it. It’s tried again each time the folder opens.',
      ),
      findsOneWidget,
    );
    expect(
      find.text('README.MD: its name doesn’t end in a lowercase .md; rename it to open it'),
      findsOneWidget,
    );
    expect(find.text('Locked: open in another app'), findsOneWidget);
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
        'You no longer have access to “Team”. Your edits that didn’t sync are kept in a separate copy, in your Synced pages.',
      ),
      findsOneWidget,
    );
    expect(counts.of(Sidebar), 0);
    expect(counts.of(VaultNoticeStack), 0);

    await tester.tap(find.text('Open the kept copy'));
    await tester.pumpAndSettle();
    expect(_workspace(tester).tabs.currentPath.value, 'server:orphaned/team/Plans.md');
  });
}
