// The vault's notices (React's App notices): the fallback vault with Try again and Choose
// folder…, a network drive dismissed for good, pages renamed or left out, and a space taken
// away.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/vaults.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/state/vault_notices.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/folder/folder_table.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/notice_scroll.dart';
import 'package:cortexmd/src/ui/page/conflict_notices.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/vault_notice_stack.dart';
import 'package:flutter/material.dart' show Scrollbar, ScrollbarTheme, TextField;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/app_fonts.dart';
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

  testWidgets('Try again keeps what a table cell held, before the vault changes', (tester) async {
    final backend = _fellBack()..properties['Projects/Native app.md'] = {'priority': 2};
    await pumpShell(tester, backend: backend);
    _workspace(tester).views.set('Projects.md', PageMode.table);
    await _workspace(tester).openPage('Projects.md', 'Projects');
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel(RegExp('^Priority of Native app')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.descendant(of: find.byType(FolderCell), matching: find.byType(TextField)),
      '5',
    );
    final gate = backend.reopening = Completer<void>();
    // Pressed from the keyboard's side: a tap would end the edit first.
    tester.widget<Pressable>(find.widgetWithText(Pressable, 'Try again')).onPressed!();
    await tester.pump();
    await tester.pump();
    expect(backend.vaultsOpened, isEmpty);
    expect(backend.properties['Projects/Native app.md']!['priority'], 5);
    gate.complete();
    await tester.pumpAndSettle();
    expect(backend.vaultsOpened, ['reopened']);
    expect(backend.propertyEdits, hasLength(1));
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

  testWidgets('a page the server does not take says why until it syncs', (tester) async {
    final backend = await pumpShell(tester);
    backend.pages['shared:acme'] = {'shared:acme:acme.md': 'Acme'};
    Future<void> hear(String side, List<Map<String, Object>> pages) async {
      final payload = jsonEncode({'side': side, 'pages': pages});
      backend.eventSink.add(AppEvent(name: 'unsaved-pages', payload: payload));
      await tester.pumpAndSettle();
    }

    const link = "a link to a page its owner hasn't shared would stop being a link there";
    await hear('shared:acme', [
      {'path': 'shared:acme:acme.md', 'reason': 'invalid path acme.md: $link', 'copy': false},
    ]);
    expect(
      find.text(
        'Your changes to “acme” haven’t synced. They are kept on this device. ${saveRefusals[link]}',
      ),
      findsOneWidget,
    );
    await hear('server', []);
    expect(find.text('Open the page'), findsOneWidget);

    await hear('shared:acme', [
      {'path': 'shared:acme:acme.conflict-d1.md', 'reason': 'something else', 'copy': true},
    ]);
    expect(find.textContaining('so your version is kept in “acme.conflict-d1”'), findsOneWidget);
    expect(find.textContaining('Undo your last change'), findsOneWidget);
    await tester.tap(find.text('Open the page'));
    await tester.pumpAndSettle();
    expect(_workspace(tester).tabs.currentPath.value, 'shared:acme:acme.conflict-d1.md');

    await hear('shared:acme', []);
    expect(find.text('Open the page'), findsNothing);
  });

  test('a page whose name the server has in other capitals says so, not to undo', () {
    const page = UnsavedPage('plan/Step/other.md', 'plan/Step/other.md already exists');
    expect(
      unsavedSummary(page, 'other'),
      'Your changes to “other” haven’t synced. They are kept on this device. '
      'The server already has a page or folder with this name, written differently, for example '
      'in other capital letters. Move this page into another page.',
    );
  });

  test('a refusal is said as in the web view', () {
    final web = File('../src/webview/problems.js').readAsStringSync();
    for (final MapEntry(key: reason, value: words) in saveRefusals.entries) {
      // The web view ends its size refusal with advice on leaving the page.
      expect(web, contains(words.substring(0, words.length - 1)), reason: reason);
    }
    for (final reason in saveRefusals.keys.take(2)) {
      expect(web, contains(reason));
    }
  });

  group('three at once', () {
    setUpAll(loadAppFonts);

    FakeBackend three() => _fellBack()
      ..network = true
      ..renamed = [
        for (var at = 0; at < 7; at++)
          RenamedPage(from: 'a:$at.md', to: 'a $at.md', linksUpdated: true),
      ]
      ..keptNames = [const KeptName(path: 'Locked.md', reason: 'inUse')];
    final list = find
        .ancestor(of: find.byType(NoticeBox).first, matching: find.byType(Scrollable))
        .first;

    testWidgets('they show whole, with no scrolling', (tester) async {
      await pumpShell(tester, backend: three());
      expect(find.byType(NoticeBox), findsNWidgets(3));
      expect(tester.state<ScrollableState>(list).position.maxScrollExtent, 0);
    });

    testDesktop('past two thirds they scroll under a bar at rest, the view below', (tester) async {
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await pumpShell(tester, backend: three(), size: const Size(900, 600));
      expect(tester.state<ScrollableState>(list).position.maxScrollExtent, greaterThan(0));
      final bar = find.descendant(of: list, matching: find.byType(Scrollbar)).first;
      expect(ScrollbarTheme.of(tester.element(bar)).thumbVisibility?.resolve({}), isTrue);
      final main = tester.getSize(find.byType(MainArea)).height;
      expect(tester.getSize(list).height, moreOrLessEquals(main * 2 / 3));
      expect(find.textContaining('more notice'), findsNothing);
    });

    testWidgets('a phone says how many lie below, and goes to the next', (tester) async {
      await pumpShell(tester, backend: three(), size: const Size(390, 600));
      final more = find.textContaining(RegExp(r'^\d more notices?$'));
      expect(more, findsOneWidget);
      final main = tester.getSize(find.byType(MainArea)).height;
      final used = tester.getSize(find.byType(NoticeScroll)).height;
      expect(used, lessThanOrEqualTo(main * 2 / 3 + 0.01), reason: 'the line takes no more room');

      for (var taps = 0; taps < 3 && more.evaluate().isNotEmpty; taps++) {
        await tester.tap(more);
        await tester.pumpAndSettle();
      }
      expect(more, findsNothing);
      final last = tester.getRect(find.byType(NoticeBox).last);
      expect(last.center.dy, lessThan(tester.getRect(list).bottom));
    });
  });
}
