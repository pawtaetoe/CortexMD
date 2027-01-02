// Settings as short pages: the list beside the open one, the list and then the page on a phone
// and in a narrow window, and the way back up.
import 'package:cortexmd/src/state/phone_nav.dart';
import 'package:cortexmd/src/state/settings_part.dart';
import 'package:cortexmd/src/ui/kit/choice_strip.dart';
import 'package:cortexmd/src/ui/settings/settings_list.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/app_fonts.dart';
import 'support/fake_backend.dart';
import 'support/settings_harness.dart';
import 'support/shell_harness.dart';

const _phone = Size(390, 844);

SettingsPage? _page(WidgetTester tester) => shellWorkspace(tester).settingsPage.value;

// The row of the list whose page is open.
String _openRow(WidgetTester tester) => tester
    .widgetList<SettingsListRow>(find.byType(SettingsListRow))
    .singleWhere((row) => row.open)
    .name;

void _on(TargetPlatform platform, String name, Future<void> Function(WidgetTester tester) body) =>
    testWidgets(name, (tester) async {
      debugDefaultTargetPlatformOverride = platform;
      try {
        await body(tester);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });

void main() {
  setUpAll(loadAppFonts);

  group('in a wide window', () {
    testWidgets('the list stays beside the open page, Look at first', (tester) async {
      await pumpShell(tester);
      shellWorkspace(tester).openSettings();
      await tester.pumpAndSettle();
      expect(_openRow(tester), 'Look');
      expect(inSettings(find.text('Theme')), findsOneWidget);

      await openSettingsPage(tester, 'Writing');
      expect(_openRow(tester), 'Writing');
      expect(inSettings(find.text('Theme')), findsNothing);
      expect(inSettings(find.text('Check spelling')), findsOneWidget);
    });

    testWidgets('a page one click deeper keeps its parent marked, and goes back to it', (
      tester,
    ) async {
      await pumpShell(tester);
      await openSettingsPage(tester, 'Agents', then: 'Agents on this computer');
      expect(_page(tester), SettingsPage.localAgents);
      expect(_openRow(tester), 'Agents');

      await tester.tap(find.byTooltip('Back to Agents'));
      await tester.pumpAndSettle();
      expect(_page(tester), SettingsPage.agents);
      expect(find.byTooltip('Back to Agents'), findsNothing);
    });

    testWidgets('opened again, it shows the page it was left on', (tester) async {
      await pumpShell(tester);
      await openSettingsPage(tester, 'GitHub');
      await tester.tap(find.text('Calendar'));
      await tester.pumpAndSettle();
      shellWorkspace(tester).openSettings();
      await tester.pumpAndSettle();
      expect(_openRow(tester), 'GitHub');
    });
  });

  testWidgets('signed out, Devices leads to Account', (tester) async {
    await pumpShell(tester);
    await openSettingsPage(tester, 'Devices');
    expect(find.text('Sign in to a server to see your devices.'), findsOneWidget);
    await tester.tap(find.text('Go to Account'));
    await tester.pumpAndSettle();
    expect(_page(tester), SettingsPage.account);
    expect(find.text('Server address'), findsOneWidget);
  });

  _on(TargetPlatform.linux, 'a narrow window shows the list, then the page with a way back', (
    tester,
  ) async {
    await pumpShell(tester, size: const Size(760, 800));
    shellWorkspace(tester).openSettings();
    await tester.pumpAndSettle();
    expect(find.byType(SettingsListScreen), findsOneWidget);
    expect(inSettings(find.text('Theme')), findsNothing);

    await openSettingsPage(tester, 'Look');
    expect(find.byType(SettingsListScreen), findsNothing);
    await tester.tap(find.byTooltip('Back to Settings'));
    await tester.pumpAndSettle();
    expect(find.byType(SettingsListScreen), findsOneWidget);
  });

  group('on a phone', () {
    _on(TargetPlatform.android, 'Back goes up a page at a time, then out to Pages', (tester) async {
      await pumpShell(
        tester,
        backend: FakeBackend(paired: true)..serverUrl = 'https://cortex.example.com',
        size: _phone,
      );
      await openSettingsPage(tester, 'Account', then: 'Server');
      expect(_page(tester), SettingsPage.server);

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(_page(tester), SettingsPage.account);
      await tester.tap(find.byTooltip('Back'));
      await tester.pumpAndSettle();
      expect(find.byType(SettingsListScreen), findsOneWidget);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(shellWorkspace(tester).phoneNav.current.value, Destination.pages);
    });

    _on(TargetPlatform.android, 'the list says what each page is set to', (tester) async {
      final fake = FakeBackend();
      fake.github.token = 'none';
      await pumpShell(tester, backend: fake, size: _phone);
      shellWorkspace(tester).openSettings();
      await tester.pumpAndSettle();
      expect(find.text('Not signed in'), findsOneWidget);
      expect(find.text('Same as device'), findsOneWidget);
      expect(find.text('Off'), findsOneWidget);
    });

    _on(TargetPlatform.android, 'a strip of choices runs across the screen', (tester) async {
      await pumpShell(tester, size: _phone);
      await openSettingsPage(tester, 'Look');
      for (final strip in find.byWidgetPredicate((each) => each is ChoiceStrip).evaluate()) {
        expect(strip.size!.width, closeTo(_phone.width - 32, 3));
      }
    });
  });

  // The rows and the sidebar follow the window, with the same margin at both sides of the page.
  _on(TargetPlatform.linux, 'a wider window gives the rows and the sidebar more room', (
    tester,
  ) async {
    await pumpShell(tester, size: const Size(1280, 800));
    await openSettingsPage(tester, 'Look');
    var sidebar = 0.0;
    var rows = 0.0;
    for (final width in [1280.0, 1920.0, 2560.0, 3840.0]) {
      tester.view.physicalSize = Size(width, 1000);
      await tester.pumpAndSettle();
      final list = tester.getRect(find.byType(SettingsListRow).first);
      final view = tester.getRect(find.byType(SettingsView));
      final row = tester.getRect(inSettings(find.byType(SettingsRows)).first);
      final pane = tester.getRect(
        find.ancestor(of: find.byType(SettingsRows).first, matching: find.byType(ListView)).first,
      );
      expect(pane.right - row.right, closeTo(row.left - pane.left, 0.1), reason: '$width');
      expect(row.width, greaterThanOrEqualTo(pane.width * 0.85), reason: '$width');
      expect(row.width, greaterThan(rows));
      expect(list.left, greaterThan(view.left));
      expect(view.left, greaterThan(sidebar));
      rows = row.width;
      sidebar = view.left;
    }
  });

  // No page overflows, at the narrowest width and the largest text.
  for (final (size, scale) in const [
    (Size(320, 640), 1.0),
    (Size(320, 640), 2.0),
    (Size(1280, 800), 1.0),
    (Size(1280, 800), 2.0),
  ]) {
    final phone = size.width < 600;
    testWidgets('every page fits ${size.width.round()} px at ${scale}x text', (tester) async {
      debugDefaultTargetPlatformOverride = phone ? TargetPlatform.android : TargetPlatform.linux;
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      try {
        await pumpShell(
          tester,
          backend: FakeBackend(paired: true)..serverUrl = 'https://cortex.example.com',
          size: size,
        );
        final workspace = shellWorkspace(tester)..openSettings();
        await tester.pumpAndSettle();
        for (final page in [null, ...SettingsPage.values]) {
          workspace.settingsPage.value = page;
          await tester.pumpAndSettle();
          expect(tester.takeException(), isNull, reason: '$page');
          expect(find.byType(SettingsView), findsOneWidget);
        }
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });
  }
}
