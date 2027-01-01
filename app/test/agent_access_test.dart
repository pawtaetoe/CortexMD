// Settings → Advanced → Agent access (docs/02 §6): the local endpoint's switch, port and
// status, Copy the setup text and Replace token…; and Connect Claude Code.
import 'dart:async';

import 'package:cortexmd/src/ui/kit/app_switch.dart';
import 'package:cortexmd/src/rust/api/agents.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/settings/advanced_settings.dart';
import 'package:cortexmd/src/ui/settings/agent_access_settings.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Finder _portField() => find.descendant(
  of: find.ancestor(of: find.text('Port'), matching: find.byType(SettingsField)),
  matching: find.byType(TextField),
);

Future<void> _tapShown(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pumpAndSettle();
  await tester.tap(target);
  await tester.pumpAndSettle();
}

Future<void> _openAgentAccess(WidgetTester tester) async {
  await tester.tap(find.text('Settings'));
  await tester.pumpAndSettle();
  final settings = find
      .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
      .first;
  await tester.scrollUntilVisible(find.text('Advanced'), 300, scrollable: settings);
  await _tapShown(tester, find.text('Advanced'));
  await tester.scrollUntilVisible(find.text('Copy the setup text'), 300, scrollable: settings);
  await tester.pumpAndSettle();
}

LabelButton _connectButton(WidgetTester tester) =>
    tester.widget(find.widgetWithText(LabelButton, 'Connect Claude Code'));

void main() {
  testWidgets('Connect Claude Code connects once at a time and lists its token', (tester) async {
    final backend = FakeBackend(paired: true)..claudeGate = Completer<void>();
    await pumpShell(tester, backend: backend);
    await _openAgentAccess(tester);
    await tester.ensureVisible(find.text('Connect Claude Code'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Connect Claude Code'));
    await tester.pump();
    expect(_connectButton(tester).busy, isTrue);

    backend.claudeGate!.complete();
    await tester.pumpAndSettle();
    expect(_connectButton(tester).busy, isFalse);
    expect(find.text('Connected. Start a new Claude Code session to use it.'), findsOneWidget);
    expect(backend.tokens, hasLength(1));
    expect(find.textContaining('Claude Code on ', skipOffstage: false), findsOneWidget);
  });

  testWidgets('an earlier token that still works is said after connecting', (tester) async {
    final backend = FakeBackend(paired: true)..claudeTokenKept = true;
    await pumpShell(tester, backend: backend);
    await _openAgentAccess(tester);
    await _tapShown(tester, find.text('Connect Claude Code'));
    expect(find.textContaining('Its earlier token still works'), findsOneWidget);
  });

  testWidgets('why connecting failed shows, and trying again clears it', (tester) async {
    final backend = FakeBackend(paired: true)
      ..claudeFails = const BridgeError(code: 'NOT_FOUND', message: 'Claude Code isn’t installed.');
    await pumpShell(tester, backend: backend);
    await _openAgentAccess(tester);
    await _tapShown(tester, find.text('Connect Claude Code'));
    expect(find.text('Claude Code isn’t installed.'), findsOneWidget);
    expect(backend.tokens, isEmpty);

    backend.claudeFails = null;
    await _tapShown(tester, find.text('Connect Claude Code'));
    expect(find.text('Claude Code isn’t installed.'), findsNothing);
    expect(find.textContaining('Connected.'), findsOneWidget);
  });

  testWidgets('signed out, the button is off and says why', (tester) async {
    await pumpShell(tester);
    await _openAgentAccess(tester);
    const why = 'Sign in to a server in Settings → Server to connect Claude Code.';
    expect(find.text(why), findsOneWidget);
    expect(_connectButton(tester).onPressed, isNull);
  });

  testWidgets('signing in elsewhere in Settings turns the button on', (tester) async {
    tester.view.physicalSize = const Size(1400, 6000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final seen = ValueNotifier(0);
    addTearDown(seen.dispose);
    final backend = await pumpShell(tester);
    final workspace = shellWorkspace(tester);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: AdvancedSettings(workspace: workspace, serverSeen: seen),
          ),
        ),
      ),
    );
    await _tapShown(tester, find.text('Advanced'));
    expect(_connectButton(tester).onPressed, isNull);

    backend.paired = true;
    seen.value++;
    await tester.pumpAndSettle();
    expect(_connectButton(tester).onPressed, isNotNull);
  });

  testWidgets('Advanced shows the endpoint running, and turning it off says Off', (tester) async {
    final backend = await pumpShell(tester);
    await _openAgentAccess(tester);
    expect(find.text('Running on port 7457'), findsOneWidget);

    final counts = BuildCounts()..start();
    await _tapShown(tester, find.byType(AppSwitch).last);
    expect(backend.agents.enabled, isFalse);
    expect(find.text('Off'), findsOneWidget);
    // Only the section redraws, not Settings around it or the sidebar.
    expect(counts.of(Sidebar), 0);
    expect(counts.of(SettingsView), 0);
    expect(counts.of(AgentAccessSection), 1);
  });

  testWidgets('a port outside 1024–65535 is refused; a good one applies', (tester) async {
    final backend = await pumpShell(tester);
    await _openAgentAccess(tester);
    // A phone opens its number keys for it.
    expect(tester.widget<TextField>(_portField()).keyboardType, TextInputType.number);
    await tester.enterText(_portField(), '80');
    await tester.pumpAndSettle();
    expect(find.text('Choose a port from 1024 to 65535.'), findsOneWidget);

    await tester.enterText(_portField(), '8123');
    await tester.pumpAndSettle();
    await _tapShown(tester, find.text('Apply'));
    expect(backend.agents.port, 8123);
    expect(find.text('Running on port 8123'), findsOneWidget);
  });

  testWidgets('Copy the setup text copies it; a new token says to copy it again', (tester) async {
    final backend = FakeBackend()
      ..agents = const AgentAccess(enabled: true, port: 7457, status: 'running', tokenSaved: false);
    await pumpShell(tester, backend: backend);
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (
      call,
    ) async {
      if (call.method == 'Clipboard.setData') {
        copied = (call.arguments as Map)['text'] as String?;
      }
      return null;
    });
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await _openAgentAccess(tester);
    expect(find.textContaining('can’t use this computer’s password store'), findsOneWidget);

    await _tapShown(tester, find.text('Copy the setup text'));
    expect(copied, contains('cortexmd'));
    expect(find.text('Copied the setup text.'), findsOneWidget);

    await _tapShown(tester, find.text('Replace token…'));
    await _tapShown(tester, find.text('Replace token'));
    expect(backend.endpointTokens, 1);
    expect(find.text('New token made. Copy the setup text again for your agents.'), findsOne);
  });

  testWidgets('the token stays as it is until replacing it is confirmed', (tester) async {
    final backend = await pumpShell(tester);
    await _openAgentAccess(tester);
    await _tapShown(tester, find.text('Replace token…'));
    expect(find.text('Replace the token?'), findsOneWidget);
    expect(
      find.text(
        'Agents set up with the old one stop working until you give them the new setup text.',
      ),
      findsOneWidget,
    );
    expect(backend.endpointTokens, 0);

    await _tapShown(tester, find.text('Cancel'));
    expect(backend.endpointTokens, 0);
    expect(find.textContaining('New token made'), findsNothing);

    await _tapShown(tester, find.text('Replace token…'));
    await _tapShown(tester, find.text('Replace token'));
    expect(backend.endpointTokens, 1);
  });

  testWidgets('what became of the token shows whole at twice the text', (tester) async {
    await pumpShell(tester);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await _openAgentAccess(tester);
    await _tapShown(tester, find.text('Replace token…'));
    await _tapShown(tester, find.text('Replace token'));
    final note = tester.renderObject<RenderBox>(find.textContaining('New token made'));
    expect(note.size.height, note.getMinIntrinsicHeight(note.size.width));
  });
}
