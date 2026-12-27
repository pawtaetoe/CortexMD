// Copying a device's link, an invite or an agent's token: the button says "Copied" for two
// seconds at the same width, and screen readers are told.
import 'dart:async';

import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/settings/account_sections.dart';
import 'package:cortexmd/src/ui/settings/add_device_sheet.dart';
import 'package:cortexmd/src/ui/settings/server_settings.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _link = 'cortexmd://join?server=https%3A%2F%2Fcortex.example.com&code=';

typedef _Place = ({
  String name,
  Widget Function(Workspace workspace) shown,
  // Makes what there is to copy.
  Future<void> Function(WidgetTester tester) make,
  String button,
  String copies,
  String announced,
});

Future<void> _tap(WidgetTester tester, String words) async {
  await tester.ensureVisible(find.text(words).first);
  await tester.tap(find.text(words).first);
  await tester.pumpAndSettle();
}

Future<void> _invite(WidgetTester tester) async {
  final fields = find.descendant(of: find.byType(PeopleSection), matching: find.byType(TextField));
  await tester.enterText(fields.at(0), 'Alan Turing');
  await tester.enterText(fields.at(1), 'alan@example.com');
  await _tap(tester, 'Invite');
}

final _places = <_Place>[
  (
    name: 'Add a device',
    shown: (workspace) => AddDeviceSheet(backend: workspace.backend),
    make: (_) async {},
    button: 'Copy link',
    copies: '${_link}K7QDM-2XPWB&device=1',
    announced: 'Link copied',
  ),
  (
    name: 'An invite',
    shown: (workspace) => _panel(PeopleSection(workspace: workspace)),
    make: _invite,
    button: 'Copy link',
    copies: '${_link}INVITE-1',
    announced: 'Invite link copied',
  ),
  (
    name: 'An agent’s token',
    shown: (workspace) => _panel(AgentTokensSection(workspace: workspace)),
    make: (tester) async {
      await tester.enterText(find.byType(EditableText).last, 'Helper');
      await _tap(tester, 'Create token');
    },
    button: 'Copy token',
    copies: 'cmd_agent_secret_token-1',
    announced: 'Token copied',
  ),
];

Widget _panel(Widget section) => PanelCard(label: 'Section', child: section);

// Opens `place` over the app, ready to copy; what is copied from then on.
Future<List<String>> _open(WidgetTester tester, _Place place) async {
  final fake = FakeBackend(paired: true)
    ..serverUrl = 'https://cortex.example.com'
    ..tokens.clear();
  await pumpShell(tester, backend: fake);
  final workspace = shellWorkspace(tester);
  unawaited(showPanel<void>(tester.element(find.byType(Shell)), (_) => place.shown(workspace)));
  await tester.pumpAndSettle();
  final copied = <String>[];
  final messenger = tester.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
    if (call.method == 'Clipboard.setData') copied.add((call.arguments as Map)['text'] as String);
    return null;
  });
  addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));
  await place.make(tester);
  await tester.ensureVisible(find.text(place.button));
  await tester.pumpAndSettle();
  return copied;
}

void main() {
  for (final place in _places) {
    for (final scale in [1.0, 2.0]) {
      testWidgets('${place.name} says Copied for two seconds at text size $scale', (tester) async {
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final copied = await _open(tester, place);
        final before = tester.getRect(find.widgetWithText(LabelButton, place.button));
        tester.takeAnnouncements();

        await tester.tap(find.text(place.button));
        await tester.pump();
        await tester.pump();
        expect(copied, [place.copies]);
        expect(find.text('Copied'), findsOneWidget);
        expect(find.text(place.button), findsNothing);
        expect(tester.getRect(find.widgetWithText(LabelButton, 'Copied')), before);
        expect(tester.takeAnnouncements().map((said) => said.message), [place.announced]);

        await tester.pump(const Duration(milliseconds: 1900));
        expect(find.text('Copied'), findsOneWidget);
        await tester.pump(const Duration(milliseconds: 200));
        expect(find.text('Copied'), findsNothing);
        expect(tester.getRect(find.widgetWithText(LabelButton, place.button)), before);
      });
    }
  }

  testWidgets('copying again starts the two seconds over', (tester) async {
    final copied = await _open(tester, _places.first);
    await tester.tap(find.text('Copy link'));
    await tester.pump(const Duration(milliseconds: 1500));
    await tester.tap(find.text('Copied'));
    await tester.pump(const Duration(milliseconds: 1500));
    expect(copied, hasLength(2));
    expect(find.text('Copied'), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 600));
    expect(find.text('Copy link'), findsOneWidget);
  });

  testWidgets('another invite’s link isn’t called copied', (tester) async {
    final copied = await _open(tester, _places[1]);
    await tester.tap(find.text('Copy link'));
    await tester.pump();
    await tester.pump();
    expect(find.text('Copied'), findsOneWidget);
    await _invite(tester);
    expect(find.text('Copied'), findsOneWidget, reason: 'the same link');
    await tester.ensureVisible(find.text('More…').last);
    await tester.tap(find.text('More…').last);
    await tester.pump(const Duration(milliseconds: 400));
    await tester.tap(find.text('Send new invite'));
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('${_link}INVITE-2'), findsOneWidget);
    expect(find.text('Copied'), findsNothing);
    expect(find.text('Copy link'), findsOneWidget);
    expect(copied, ['${_link}INVITE-1']);
  });
}
