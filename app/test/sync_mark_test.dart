// The sync mark beside the Server heading (docs/03 §4; the React app's SyncIndicator): what
// it shows for each status, its words, Settings on a press, and that a status change
// rebuilds only the mark.
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/settings.dart';
import 'package:cortexmd/src/state/sync_watch.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/editor/note_saver.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/section_heading.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/sync_mark.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

// 9 Dec 2026, 10:30 local time.
final _lastSynced = DateTime(2026, 12, 9, 10, 30).millisecondsSinceEpoch ~/ 1000;
const _failed = 'Couldn’t sync. CortexMD tries again when you change something or come back to it.';
const _onlyHere = 'Saved on this device. Syncs when you’re back online.';
// As the app's other dates read it.
const _when = 'Wed, Dec 9, 10:30 AM';

void _send(FakeBackend backend, {String? reach, required String state, int? lastSynced}) =>
    backend.eventSink.add(
      AppEvent(
        name: 'sync-status',
        payload: jsonEncode({'reach': reach, 'state': state, 'lastSynced': lastSynced}),
      ),
    );

Future<FakeBackend> _paired(WidgetTester tester, SyncStatus first) =>
    pumpShell(tester, backend: FakeBackend(paired: true)..sync = first);

Icon _icon(WidgetTester tester) =>
    tester.widget<Icon>(find.descendant(of: find.byType(SyncFace), matching: find.byType(Icon)));

void main() {
  group('syncView', () {
    test('says nothing before a first sync, and the tick after', () {
      expect(syncView(null), isNull);
      expect(syncView(const SyncStatus(reach: SyncReach.online, state: SyncState.idle)), isNull);
      expect(
        syncView(const SyncStatus(reach: SyncReach.online, state: SyncState.idle, lastSynced: 5)),
        const SyncView(SyncLook.synced, lastSynced: 5),
      );
    });

    test('puts what the user must do first, as the React app does', () {
      SyncLook? look(SyncReach? reach, SyncState state) =>
          syncView(SyncStatus(reach: reach, state: state, lastSynced: 1))?.look;
      expect(look(SyncReach.offline, SyncState.syncing), SyncLook.syncing);
      expect(look(SyncReach.online, SyncState.updateRequired), SyncLook.attention);
      expect(look(SyncReach.refused, SyncState.idle), SyncLook.attention);
      expect(look(SyncReach.offline, SyncState.failed), SyncLook.attention);
      expect(look(SyncReach.offline, SyncState.idle), SyncLook.offline);
      expect(
        syncView(const SyncStatus(reach: SyncReach.refused, state: SyncState.idle))?.problem,
        'This device isn’t syncing. Sign it in again to keep your Synced pages up to date.',
      );
      expect(
        syncView(const SyncStatus(reach: SyncReach.online, state: SyncState.failed))?.problem,
        _failed,
      );
    });

    test('an event heard before the first answer wins', () async {
      final answer = Completer<SyncStatus>();
      final watch = SyncWatch(() => answer.future);
      final asked = watch.ask();
      watch.heard(jsonEncode({'reach': 'offline', 'state': 'idle', 'lastSynced': null}));
      answer.complete(const SyncStatus(reach: SyncReach.online, state: SyncState.syncing));
      await asked;
      expect(watch.view.value?.look, SyncLook.offline);
    });

    test('a payload it can’t read changes nothing', () {
      final watch = SyncWatch(() async => const SyncStatus(state: SyncState.idle));
      watch.heard(jsonEncode({'state': 'dancing'}));
      watch.heard('[]');
      expect(watch.view.value, isNull);
    });
  });

  testWidgets('no Server side, no mark', (tester) async {
    await pumpShell(tester);
    expect(find.byType(SyncMark), findsNothing);
  });

  testWidgets('before a first sync the slot is there but empty', (tester) async {
    await _paired(tester, const SyncStatus(reach: SyncReach.online, state: SyncState.idle));
    expect(find.byType(SyncMark), findsOneWidget);
    expect(find.byType(SyncFace), findsNothing);
    expect(tester.getSize(find.byType(SyncMark)), const Size(22, 22));
  });

  testWidgets('synced shows a muted tick with when, as label and tooltip', (tester) async {
    await _paired(
      tester,
      SyncStatus(reach: SyncReach.online, state: SyncState.idle, lastSynced: _lastSynced),
    );
    expect(_icon(tester).icon, AppIcons.synced);
    expect(_icon(tester).color, Palette.light.muted);
    expect(find.bySemanticsLabel('Last synced $_when'), findsOneWidget);
    expect(find.byTooltip('Last synced $_when'), findsOneWidget);
  });

  testWidgets('events change the mark: syncing, offline, then refused in amber', (tester) async {
    final backend = await _paired(
      tester,
      SyncStatus(reach: SyncReach.online, state: SyncState.idle, lastSynced: _lastSynced),
    );

    _send(backend, reach: 'online', state: 'syncing', lastSynced: _lastSynced);
    // The event lands after the first frame; the fade ends by the third.
    await tester.pump();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 200));
    expect(_icon(tester).icon, AppIcons.syncing);
    expect(find.bySemanticsLabel('Syncing…'), findsOneWidget);

    _send(backend, reach: 'offline', state: 'idle', lastSynced: _lastSynced);
    await tester.pumpAndSettle();
    expect(_icon(tester).icon, AppIcons.offline);
    expect(
      find.bySemanticsLabel(
        'Offline. Synced pages stay editable and sync when you’re back online. '
        'Last synced $_when.',
      ),
      findsOneWidget,
    );

    _send(backend, reach: 'refused', state: 'idle', lastSynced: _lastSynced);
    await tester.pumpAndSettle();
    expect(_icon(tester).icon, AppIcons.error);
    expect(_icon(tester).color, Palette.light.attention);
  });

  for (final size in [const Size(1440, 900), const Size(320, 640)]) {
    for (final scale in [1.0, 2.0]) {
      testWidgets('offline says so in words, whole, at ${size.width} wide and $scale text', (
        tester,
      ) async {
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await pumpShell(
          tester,
          size: size,
          backend: FakeBackend(paired: true)
            ..sync = SyncStatus(
              reach: SyncReach.offline,
              state: SyncState.idle,
              lastSynced: _lastSynced,
            ),
        );
        // A phone lists the pages on its Pages tab.
        final words = find.descendant(of: find.byType(SyncFace), matching: find.text('Offline'));
        expect(words, findsOneWidget);
        final paragraph = tester.renderObject<RenderParagraph>(words);
        // One line, so the word is never broken.
        expect(
          paragraph.size.width,
          greaterThanOrEqualTo(paragraph.getMaxIntrinsicWidth(double.infinity)),
        );
        expect(words.hitTestable(), findsOneWidget);
        expect(tester.takeException(), isNull);
      });
    }
  }

  testWidgets('the arrows stay still under reduced motion', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
      disableAnimations: true,
    );
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await _paired(tester, const SyncStatus(reach: SyncReach.online, state: SyncState.syncing));
    // Settles: nothing keeps turning.
    await tester.pumpAndSettle();
    expect(_icon(tester).icon, AppIcons.syncing);
  });

  testWidgets('a press opens Settings', (tester) async {
    await _paired(tester, const SyncStatus(reach: SyncReach.refused, state: SyncState.idle));
    await tester.tap(find.byType(SyncFace));
    await tester.pumpAndSettle();
    expect(shellWorkspace(tester).tabs.current.value, const SettingsTarget());
  });

  group('the notice when sync needs the user', () {
    const refused =
        'This device isn’t syncing. Sign it in again to keep your Synced pages up to date.';

    testWidgets('shows above the page with Sign in again, and goes once sync recovers', (
      tester,
    ) async {
      final backend = await _paired(
        tester,
        SyncStatus(reach: SyncReach.refused, state: SyncState.idle, lastSynced: _lastSynced),
      );
      expect(find.text(refused), findsOneWidget);

      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();
      expect(shellWorkspace(tester).tabs.current.value, const SettingsTarget());
      // Still there on Settings, since the user hasn't fixed it yet.
      expect(find.text(refused), findsOneWidget);

      _send(backend, reach: 'online', state: 'idle', lastSynced: _lastSynced + 60);
      await tester.pumpAndSettle();
      expect(find.text(refused), findsNothing);
    });

    testWidgets('says to update when the server needs a newer CortexMD', (tester) async {
      await _paired(
        tester,
        SyncStatus(reach: SyncReach.online, state: SyncState.updateRequired, lastSynced: 1),
      );
      expect(find.text('Update CortexMD to keep syncing'), findsOneWidget);
    });

    testWidgets('starts a round with Try again when the last one failed', (tester) async {
      final backend = await _paired(
        tester,
        SyncStatus(reach: SyncReach.online, state: SyncState.failed, lastSynced: _lastSynced),
      );
      expect(find.text(_failed), findsOneWidget);
      expect(find.text('Open Settings'), findsNothing);
      final before = backend.foregrounds;
      await tester.tap(find.text('Try again'));
      await tester.pumpAndSettle();
      expect(backend.foregrounds, before + 1);
      expect(shellWorkspace(tester).tabs.current.value, isNot(const SettingsTarget()));
    });

    testWidgets('stays out while synced, offline or syncing', (tester) async {
      final backend = await _paired(
        tester,
        SyncStatus(reach: SyncReach.online, state: SyncState.idle, lastSynced: _lastSynced),
      );
      expect(find.text('Open Settings'), findsNothing);
      for (final (reach, state) in [('offline', 'idle'), ('online', 'syncing')]) {
        _send(backend, reach: reach, state: state, lastSynced: _lastSynced);
        // The turning arrows never settle, so pump past the event and the fade.
        await tester.pump();
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 200));
        expect(find.text('Open Settings'), findsNothing, reason: '$reach $state');
      }
    });

    testWidgets('shows on a phone with the page list drawer closed', (tester) async {
      await pumpShell(
        tester,
        size: const Size(390, 844),
        backend: FakeBackend(paired: true)
          ..sync = const SyncStatus(reach: SyncReach.refused, state: SyncState.idle),
      );
      expect(find.byType(Drawer), findsNothing);
      expect(find.text(refused), findsOneWidget);
      expect(find.text('Sign in again'), findsOneWidget);
    });
  });

  group('a page’s save line', () {
    // Opens the page, sets a property on it and lets it save.
    Future<FakeBackend> save(
      WidgetTester tester,
      String path, {
      required String reach,
      Size size = const Size(1440, 900),
    }) async {
      final backend = await pumpShell(
        tester,
        size: size,
        backend: FakeBackend(paired: true)
          ..sync = SyncStatus(
            reach: reach == 'offline' ? SyncReach.offline : SyncReach.online,
            state: SyncState.idle,
            lastSynced: _lastSynced,
          ),
      );
      final workspace = shellWorkspace(tester);
      await workspace.openPage(path, 'Page');
      await tester.pumpAndSettle();
      workspace.pages.setProperty(path, 'status', 'active');
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      return backend;
    }

    testWidgets('says a Synced page saved offline is only on this device, until back online', (
      tester,
    ) async {
      final backend = await save(tester, 'server:Team notes.md', reach: 'offline');
      expect(find.text(_onlyHere), findsOneWidget);
      expect(find.text('Saved'), findsNothing);

      _send(backend, reach: 'online', state: 'idle', lastSynced: _lastSynced + 60);
      await tester.pumpAndSettle();
      expect(find.text('Saved'), findsOneWidget);
      expect(find.text(_onlyHere), findsNothing);
    });

    testWidgets('says Saved on a This device page, and on a Synced one online', (tester) async {
      await save(tester, 'Journal.md', reach: 'offline');
      expect(find.text('Saved'), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
      await save(tester, 'server:Team notes.md', reach: 'online');
      expect(find.text('Saved'), findsOneWidget);
    });

    testWidgets('doesn’t promise to sync a page the server refuses', (tester) async {
      final backend = await save(tester, 'server:Team notes.md', reach: 'offline');
      backend.eventSink.add(
        AppEvent(
          name: 'unsaved-pages',
          payload: jsonEncode({
            'side': 'server',
            'pages': [
              {'path': 'server:Team notes.md', 'reason': 'too large'},
            ],
          }),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text(_onlyHere), findsNothing);
      expect(find.text('Saved'), findsOneWidget);
    });

    testWidgets('fits and keeps its height through a save, at any width and text size', (
      tester,
    ) async {
      final saving = ValueNotifier<SaveState>(const SaveIdle());
      final none = ValueNotifier(0);
      addTearDown(saving.dispose);
      addTearDown(none.dispose);
      for (final scale in [1.0, 1.3, 1.6, 2.0]) {
        for (var width = 240.0; width <= 760; width += 40) {
          final at = '$width at $scale';
          saving.value = const SaveIdle();
          await tester.pumpWidget(
            MaterialApp(
              home: MediaQuery.withClampedTextScaling(
                minScaleFactor: scale,
                maxScaleFactor: scale,
                child: Align(
                  alignment: Alignment.topLeft,
                  child: SizedBox(
                    width: width,
                    child: SaveLine(saving: saving, syncWait: (changes: none, now: () => true)),
                  ),
                ),
              ),
            ),
          );
          final height = tester.getSize(find.byType(SaveLine)).height;
          saving.value = const SaveRunning();
          await tester.pump();
          expect(tester.getSize(find.byType(SaveLine)).height, height, reason: at);
          saving.value = const SaveDone(merged: false);
          await tester.pump();
          expect(tester.getSize(find.byType(SaveLine)).height, height, reason: at);
          final words = tester.renderObject<RenderParagraph>(find.text(_onlyHere));
          expect(words.didExceedMaxLines, isFalse, reason: at);
          expect(tester.takeException(), isNull, reason: at);
        }
      }
    });
  });

  testDesktop('a status change rebuilds the mark only', (tester) async {
    final backend = await _paired(
      tester,
      SyncStatus(reach: SyncReach.online, state: SyncState.idle, lastSynced: _lastSynced),
    );
    await tester.tap(find.descendant(of: find.byType(Sidebar), matching: find.text('Journal')));
    await tester.pumpAndSettle();

    final counts = BuildCounts()..start();
    _send(backend, reach: 'online', state: 'idle', lastSynced: _lastSynced + 60);
    // The event lands, before the trees are read again on it.
    await tester.pump();
    await tester.pump();
    counts.stop();

    expect(counts.of(SyncFace), 1);
    expect(counts.of(SyncMark), 0);
    expect(counts.of(SectionHeading), 0);
    expect(counts.of(RowBody), 0);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(MainArea), 0);
    await tester.pumpAndSettle();
  });
}
