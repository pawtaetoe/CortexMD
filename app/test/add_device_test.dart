// Add a device (docs/06 §3): the signed-in device's sheet with a link and a code, and the new
// device signing in from that link or from the server and code typed, over fakes.
import 'package:cortexmd/src/ui/join_sheet.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/settings/add_device_sheet.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _server = 'https://cortex.example.com';
const _deviceLink =
    'cortexmd://join?server=https%3A%2F%2Fcortex.example.com&code=K7QDM-2XPWB&device=1';
const _usedCode =
    'That code isn’t valid anymore: it was used, has expired or was mistyped. On your other '
    'device, choose Add a device again for a new one.';

// The text field under the label `label` in the open panel.
Finder _field(String label) => find.descendant(
  of: find.ancestor(of: find.text(label), matching: find.byType(SettingsField)),
  matching: find.byType(TextField),
);

Future<void> _tapShown(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pumpAndSettle();
  await tester.tap(target);
  await tester.pumpAndSettle();
}

Future<void> _openSettings(WidgetTester tester) async {
  await tester.tap(find.text('Settings'));
  await tester.pumpAndSettle();
}

Future<void> _scrollTo(WidgetTester tester, Finder target) async {
  await tester.scrollUntilVisible(
    target,
    300,
    scrollable: find
        .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
        .first,
  );
  await tester.pumpAndSettle();
}

// Copies made while the test runs.
List<String> _recordCopies(WidgetTester tester) {
  final copied = <String>[];
  final messenger = tester.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
    if (call.method == 'Clipboard.setData') copied.add((call.arguments as Map)['text'] as String);
    return null;
  });
  addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));
  return copied;
}

void main() {
  group('Add a device sheet', () {
    testWidgets('shows a link to copy, and the server and code to type', (tester) async {
      final fake = FakeBackend(paired: true)..serverUrl = _server;
      await pumpShell(tester, backend: fake);
      final copied = _recordCopies(tester);
      await _openSettings(tester);
      await _scrollTo(tester, find.text('Add a device…'));
      await _tapShown(tester, find.text('Add a device…'));

      expect(find.byType(AddDeviceSheet), findsOneWidget);
      expect(fake.deviceCodes, 1);
      expect(find.text(_deviceLink), findsOneWidget);
      expect(find.text('K7QDM-2XPWB'), findsOneWidget);
      expect(
        find.descendant(of: find.byType(AddDeviceSheet), matching: find.text(_server)),
        findsOneWidget,
      );
      expect(find.textContaining('work once, until'), findsOneWidget);

      await _tapShown(tester, find.text('Copy link'));
      expect(copied, [_deviceLink]);
      await _tapShown(tester, find.text('Done'));
      expect(find.byType(AddDeviceSheet), findsNothing);
    });

    testWidgets('an expired code gives way to a button for a new one', (tester) async {
      int inSeconds(int seconds) => DateTime.now().millisecondsSinceEpoch ~/ 1000 + seconds;
      final fake = FakeBackend(paired: true)..deviceCodeEnds = inSeconds(3);
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      await _scrollTo(tester, find.text('Add a device…'));
      await _tapShown(tester, find.text('Add a device…'));
      expect(find.text('K7QDM-2XPWB'), findsOneWidget);

      await tester.runAsync(() => Future<void>.delayed(const Duration(seconds: 3)));
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('This code has expired'), findsOneWidget);
      expect(find.text('K7QDM-2XPWB'), findsNothing);
      expect(find.text('Copy link'), findsNothing);

      fake.deviceCodeEnds = inSeconds(600);
      await _tapShown(tester, find.text('Make a new code'));
      expect(fake.deviceCodes, 2);
      expect(find.text('This code has expired'), findsNothing);
      expect(find.text('K7QDM-2XPWB'), findsOneWidget);
      await _tapShown(tester, find.text('Done'));
    });
  });

  group('Join sheet for a new device', () {
    testWidgets('a device link signs in with no password to choose', (tester) async {
      final fake = FakeBackend()..paired = false;
      fake.people.joinLinkArrived(_deviceLink);
      await pumpShell(tester, backend: fake);
      await tester.pumpAndSettle();

      expect(find.text('Sign in to cortex.example.com?'), findsOneWidget);
      expect(find.byType(PasswordField), findsNothing);
      await tester.tap(find.text('Sign in'));
      await tester.pumpAndSettle();

      expect(fake.people.codeJoins.single.$1, _server);
      expect(fake.people.codeJoins.single.$2, 'K7QDM-2XPWB');
      expect(fake.people.joins, isEmpty);
      expect(find.byType(JoinSheet), findsNothing);
      expect(
        find.text('Signed in to cortex.example.com. Your synced pages show in the sidebar.'),
        findsOneWidget,
      );
    });

    testWidgets('a device link names only the server, not who sent it', (tester) async {
      final fake = FakeBackend()..paired = false;
      fake.people.joinLinkArrived(_deviceLink);
      await pumpShell(tester, backend: fake);
      await tester.pumpAndSettle();

      expect(find.textContaining('This link signs this device in to an account on'), findsOne);
      expect(find.textContaining('other device'), findsNothing);
    });

    testWidgets('a code for another server warns that this one stops syncing', (tester) async {
      final fake = FakeBackend(paired: true)..serverUrl = 'https://old.example.com';
      await pumpShell(tester, backend: fake);
      showPanel<void>(
        tester.element(find.text('Settings')),
        (context) => JoinSheet.code(workspace: shellWorkspace(tester)),
      );
      await tester.pumpAndSettle();
      const warning =
          'This device stops syncing with old.example.com. Its pages there stay on that server.';
      expect(find.text(warning), findsNothing);

      final panel = find.byType(JoinSheet);
      await tester.enterText(
        find.descendant(of: panel, matching: _field('Server address')),
        _server,
      );
      await tester.enterText(find.descendant(of: panel, matching: _field('Code')), 'K7QDM-2XPWB');
      await tester.pump();
      expect(find.text(warning), findsOneWidget);

      // The server it already syncs with gives no warning.
      await tester.enterText(
        find.descendant(of: panel, matching: _field('Server address')),
        'https://old.example.com',
      );
      await tester.pump();
      expect(find.text(warning), findsNothing);
    });

    testWidgets('a used device link says so and changes nothing', (tester) async {
      final fake = FakeBackend()..paired = false;
      fake.people.joinLinkArrived(_deviceLink.replaceFirst('K7QDM-2XPWB', 'USED'));
      await pumpShell(tester, backend: fake);
      await tester.pumpAndSettle();

      await tester.tap(find.text('Sign in'));
      await tester.pumpAndSettle();
      expect(find.text(_usedCode), findsOneWidget);
      expect(fake.paired, isFalse);
    });

    testWidgets('Sign in with a code takes the server and code typed', (tester) async {
      final fake = FakeBackend()
        ..paired = false
        ..serverUrl = '';
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      await _tapShown(tester, find.text('Sign in with a code…'));

      final sheet = find.byType(JoinSheet);
      expect(find.descendant(of: sheet, matching: find.text('Sign in with a code')), findsWidgets);
      await _tapShown(tester, find.descendant(of: sheet, matching: find.text('Sign in')));
      expect(find.text('Enter the server’s address first.'), findsOneWidget);

      final panel = find.byType(JoinSheet);
      await tester.enterText(
        find.descendant(of: panel, matching: _field('Server address')),
        _server,
      );
      await _tapShown(tester, find.descendant(of: sheet, matching: find.text('Sign in')));
      expect(find.text('Enter the code from your other device.'), findsOneWidget);

      await tester.enterText(find.descendant(of: panel, matching: _field('Code')), 'USED');
      await _tapShown(tester, find.descendant(of: sheet, matching: find.text('Sign in')));
      expect(find.text(_usedCode), findsOneWidget);
      expect(fake.people.codeJoins, isEmpty);

      await tester.enterText(find.descendant(of: panel, matching: _field('Code')), 'K7QDM 2XPWB');
      await _tapShown(tester, find.descendant(of: sheet, matching: find.text('Sign in')));
      expect(fake.people.codeJoins.single.$1, _server);
      expect(fake.people.codeJoins.single.$2, 'K7QDM2XPWB');
      expect(find.byType(JoinSheet), findsNothing);
      expect(find.text('Sign in with a code…'), findsNothing);
    });

    testWidgets('a device link pasted as the code works too', (tester) async {
      final fake = FakeBackend()
        ..paired = false
        ..serverUrl = '';
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      await _tapShown(tester, find.text('Sign in with a code…'));

      final panel = find.byType(JoinSheet);
      await tester.enterText(find.descendant(of: panel, matching: _field('Code')), _deviceLink);
      await _tapShown(
        tester,
        find.descendant(of: find.byType(JoinSheet), matching: find.text('Sign in')),
      );
      expect(fake.people.codeJoins.single.$1, _server);
      expect(fake.people.codeJoins.single.$2, 'K7QDM-2XPWB');
    });
  });
}
