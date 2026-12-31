// Desktop updates: the quiet checks after launch and daily, the download and its "is ready"
// notice with Restart to update and Later, copies told where to download instead, failures
// silent unless asked for, and Settings → About's rows.
import 'package:cortexmd/src/ui/kit/app_switch.dart';
import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/updates.dart';
import 'package:cortexmd/src/state/notices.dart';
import 'package:cortexmd/src/state/updates.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _page = 'https://github.com/pawtaetoe/CortexMD/releases/tag/v9.0.0';
const _installable = UpdateOffer(version: '9.0.0', releasePage: _page, installsHere: true);
const _byHand = UpdateOffer(version: '9.0.0', releasePage: _page, installsHere: false);
const _offline = BridgeError(
  code: 'UPDATE',
  message: 'Couldn’t reach GitHub to check for updates. Check your connection, then try again.',
);

// The whole app over `backend`, its updater checking 10 s after launch, then daily.
Future<FakeBackend> _pumpApp(WidgetTester tester, FakeBackend backend) async {
  tester.view
    ..physicalSize = const Size(1440, 900)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(CortexMdApp(start: () async => backend, updates: UpdateController.new));
  await tester.pumpAndSettle();
  return backend;
}

UpdateController _updates(WidgetTester tester) => shellWorkspace(tester).updates!;

Future<void> _openAbout(WidgetTester tester) async {
  await tester.tap(find.text('Settings'));
  await tester.pumpAndSettle();
  await tester.scrollUntilVisible(
    find.text('Check for updates automatically'),
    300,
    scrollable: find
        .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
        .first,
  );
  await tester.pumpAndSettle();
}

void main() {
  group('when it checks', () {
    testWidgets('quietly 10 s after launch, then once a day', (tester) async {
      final backend = FakeBackend();
      final updates = UpdateController(backend)..start();
      await tester.pump(const Duration(milliseconds: 9900));
      expect(backend.updates.checks, 0);
      await tester.pump(const Duration(milliseconds: 200));
      expect(backend.updates.checks, 1);
      await tester.pump(const Duration(hours: 23, minutes: 59));
      expect(backend.updates.checks, 1);
      await tester.pump(const Duration(minutes: 2));
      expect(backend.updates.checks, 2);
      expect(updates.state.value, isA<UpdateCurrent>());
      // Its next check is cancelled with it.
      updates.dispose();
    });

    testWidgets('once the app has opened', (tester) async {
      final backend = await _pumpApp(tester, FakeBackend());
      await tester.pump(const Duration(seconds: 10));
      expect(backend.updates.checks, 1);
    });

    testWidgets('never on its own with automatic checks off', (tester) async {
      final device = MemoryDeviceStore()..write('update-check', false);
      final backend = await _pumpApp(tester, FakeBackend(device: device));
      expect(_updates(tester).automatic.value, isFalse);
      await tester.pump(const Duration(hours: 25));
      expect(backend.updates.checks, 0);
    });

    testWidgets('the switch is kept on the device', (tester) async {
      final backend = await _pumpApp(tester, FakeBackend());
      expect(_updates(tester).automatic.value, isTrue);
      await _openAbout(tester);
      await tester.tap(find.byType(AppSwitch).last);
      await tester.pumpAndSettle();
      expect(backend.device.read('update-check'), isFalse);
      expect(_updates(tester).automatic.value, isFalse);
    });
  });

  group('an update this copy installs', () {
    testWidgets('downloads, then says it is ready', (tester) async {
      final backend = FakeBackend()..updates.offer = _installable;
      await _pumpApp(tester, backend);
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();
      expect(backend.updates.downloads, 1);
      expect(find.text('CortexMD 9.0.0 is ready.'), findsOneWidget);
      expect(find.text('Restart to update'), findsOneWidget);
      expect(find.text('Later'), findsOneWidget);
      // It waits for an answer rather than timing out.
      await tester.pump(const Duration(minutes: 5));
      expect(find.text('CortexMD 9.0.0 is ready.'), findsOneWidget);
    });

    testWidgets('Restart to update saves first, then installs', (tester) async {
      final backend = FakeBackend()..updates.offer = _installable;
      await _pumpApp(tester, backend);
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Restart to update'));
      await tester.pumpAndSettle();
      expect(backend.updates.installs, 1);
      expect(find.text('CortexMD 9.0.0 is ready.'), findsNothing);
    });

    testWidgets('a failed install says why', (tester) async {
      final backend = FakeBackend()..updates.offer = _installable;
      backend.updates.installFailure = const BridgeError(
        code: 'UPDATE',
        message: 'No update is ready to install.',
      );
      await _pumpApp(tester, backend);
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Restart to update'));
      await tester.pumpAndSettle();
      expect(find.text('No update is ready to install.'), findsWidgets);
      expect(_updates(tester).state.value, isA<UpdateFailed>());
    });

    testWidgets('Later hides it until the next launch', (tester) async {
      final backend = FakeBackend()..updates.offer = _byHand;
      await _pumpApp(tester, backend);
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Later'));
      await tester.pumpAndSettle();
      expect(find.text('CortexMD 9.0.0 is out.'), findsNothing);
      // The next day's check finds it again, and stays quiet.
      await tester.pump(const Duration(hours: 24));
      await tester.pumpAndSettle();
      expect(backend.updates.checks, 2);
      expect(find.text('CortexMD 9.0.0 is out.'), findsNothing);
    });
  });

  group('restarting saves first', () {
    // A controller on its own, its notices and saving given directly.
    UpdateController ready(FakeBackend backend, Notices notices, Future<bool> Function() save) {
      backend.updates.offer = _installable;
      return UpdateController(backend)..showIn(notices, saveFirst: save);
    }

    testWidgets('and stays when what was typed couldn’t be saved', (tester) async {
      final backend = FakeBackend();
      final notices = Notices();
      final updates = ready(backend, notices, () async => false);
      addTearDown(updates.dispose);
      await updates.check();
      await updates.restart();
      expect(backend.updates.installs, 0);
      expect(updates.state.value, isA<UpdateReady>());
      expect(notices.shown.value.last.words, startsWith('Couldn’t save what you typed'));
    });

    testWidgets('and installs once saved', (tester) async {
      final backend = FakeBackend();
      final saves = <int>[];
      final updates = ready(backend, Notices(), () async {
        saves.add(backend.updates.installs);
        return true;
      });
      addTearDown(updates.dispose);
      await updates.check();
      await updates.restart();
      // Saved before the install started.
      expect(saves, [0]);
      expect(backend.updates.installs, 1);
    });
  });

  group('a copy that updates by hand', () {
    testWidgets('is told it is out, with its download page', (tester) async {
      final backend = FakeBackend()..updates.offer = _byHand;
      await _pumpApp(tester, backend);
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();
      expect(backend.updates.downloads, 0);
      expect(find.text('CortexMD 9.0.0 is out.'), findsOneWidget);
      await tester.tap(find.text('Download'));
      await tester.pumpAndSettle();
      expect(backend.openedLinks, [_page]);
    });
  });

  group('failures', () {
    testWidgets('a quiet check that fails says nothing', (tester) async {
      final backend = FakeBackend()..updates.checkFailure = _offline;
      await _pumpApp(tester, backend);
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();
      expect(backend.updates.checks, 1);
      expect(find.textContaining('Couldn’t reach GitHub'), findsNothing);
      expect(_updates(tester).state.value, isA<UpdateIdle>());
    });

    testWidgets('a quiet download that fails only offers the page', (tester) async {
      final backend = FakeBackend()..updates.offer = _installable;
      backend.updates.downloadFailure = const BridgeError(
        code: 'UPDATE',
        message: 'The update was damaged on the way, so it wasn’t installed. Try again later.',
      );
      await _pumpApp(tester, backend);
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();
      expect(find.textContaining('damaged'), findsNothing);
      expect(find.text('CortexMD 9.0.0 is ready.'), findsNothing);
      expect(_updates(tester).state.value, isA<UpdateOut>());
    });

    testWidgets('a download asked for that fails says why, and keeps the page to get it from', (
      tester,
    ) async {
      final backend = FakeBackend()..updates.offer = _installable;
      backend.updates.downloadFailure = const BridgeError(
        code: 'UPDATE',
        message: 'The update was damaged on the way, so it wasn’t installed. Try again later.',
      );
      await _pumpApp(tester, backend);
      await _openAbout(tester);
      await tester.tap(find.text('Check for updates'));
      await tester.pumpAndSettle();
      final reason = find.textContaining('damaged on the way');
      expect(reason, findsOneWidget);
      expect(find.text('CortexMD 9.0.0 is out. Download it from its page.'), findsOneWidget);
      final page = find.text('Open download page');
      expect(tester.getBottomLeft(reason).dy, lessThan(tester.getTopLeft(page).dy));
      // Its icon leads the sentence, on the section's left edge.
      final line = find.ancestor(of: reason, matching: find.byType(Row)).first;
      expect(tester.getTopLeft(line).dx, tester.getTopLeft(find.text('Updates')).dx);
      await tester.tap(page);
      await tester.pumpAndSettle();
      expect(backend.openedLinks, [_page]);

      // The next day's check gets it, and the reason goes.
      backend.updates.downloadFailure = null;
      await _updates(tester).check(asked: false);
      await tester.pumpAndSettle();
      expect(reason, findsNothing);
      expect(find.text('CortexMD 9.0.0 is ready. Restart to update.'), findsOneWidget);
    });

    testWidgets('Check for updates says why it failed', (tester) async {
      final backend = FakeBackend()..updates.checkFailure = _offline;
      await _pumpApp(tester, backend);
      await _openAbout(tester);
      await tester.tap(find.text('Check for updates'));
      await tester.pumpAndSettle();
      expect(find.text(_offline.message), findsOneWidget);
      // Trying again once online clears it.
      backend.updates.checkFailure = null;
      await tester.tap(find.text('Check for updates'));
      await tester.pumpAndSettle();
      expect(find.text(_offline.message), findsNothing);
      expect(find.textContaining('You have the latest version.'), findsOneWidget);
    });
  });

  group('Settings → About', () {
    testWidgets('shows the version and that it hasn’t checked yet', (tester) async {
      await _pumpApp(tester, FakeBackend());
      await _openAbout(tester);
      expect(find.text('CortexMD 0.0.0-test'), findsOneWidget);
      expect(find.text('Not checked yet.'), findsOneWidget);
      expect(find.text('Check for updates'), findsOneWidget);
    });

    testWidgets('Check for updates downloads, then offers Restart to update', (tester) async {
      final backend = FakeBackend()..updates.offer = _installable;
      await _pumpApp(tester, backend);
      await _openAbout(tester);
      await tester.tap(find.text('Check for updates'));
      await tester.pumpAndSettle();
      expect(find.text('CortexMD 9.0.0 is ready. Restart to update.'), findsOneWidget);
      // The About button and the notice's.
      expect(find.text('Restart to update'), findsNWidgets(2));
    });

    testWidgets('a by-hand copy offers the download page', (tester) async {
      final backend = FakeBackend()..updates.offer = _byHand;
      await _pumpApp(tester, backend);
      await _openAbout(tester);
      await tester.tap(find.text('Check for updates'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Open download page'));
      await tester.pumpAndSettle();
      expect(backend.openedLinks, [_page]);
    });

    testWidgets('a phone or test app without updates shows none of it', (tester) async {
      await pumpShell(tester);
      await tester.tap(find.text('Settings'));
      await tester.pumpAndSettle();
      expect(find.text('Check for updates', skipOffstage: false), findsNothing);
    });
  });
}
