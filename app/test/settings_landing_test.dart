// When sync stops, the notice's action opens Settings at the part that fixes it: scrolled
// to it, and for a sign-in the password field ready to type in.
import 'package:cortexmd/src/rust/api/settings.dart';
import 'package:cortexmd/src/ui/sidebar/sync_mark.dart';
import 'package:cortexmd/src/state/settings_part.dart';
import 'package:cortexmd/src/state/sync_watch.dart';
import 'package:cortexmd/src/state/updates.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

SyncView? _view(SyncReach reach, SyncState state) =>
    syncView(SyncStatus(reach: reach, state: state, lastSynced: 1));

Future<FakeBackend> _stopped(WidgetTester tester, SyncStatus status, {String user = 'ada'}) =>
    pumpShell(
      tester,
      backend: FakeBackend(paired: true)
        ..sync = status
        ..serverUser = user,
    );

// A heading in Settings.
Finder _heading(String title) =>
    find.descendant(of: find.byType(SettingsView), matching: find.text(title));

// How far Settings is scrolled.
double _scrolled(WidgetTester tester) => tester
    .state<ScrollableState>(
      find.descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable)).first,
    )
    .position
    .pixels;

// The text field that has the focus.
EditableText _focused(WidgetTester tester) => tester.widget<EditableText>(
  find.byWidgetPredicate((widget) => widget is EditableText && widget.focusNode.hasFocus),
);

const _refused = SyncStatus(reach: SyncReach.refused, state: SyncState.idle, lastSynced: 1);

void main() {
  test('each problem names where in Settings it is put right', () {
    expect(_view(SyncReach.refused, SyncState.idle)?.fix, SettingsPart.signIn);
    expect(_view(SyncReach.online, SyncState.updateRequired)?.fix, SettingsPart.updates);
    expect(_view(SyncReach.online, SyncState.failed)?.fix, SettingsPart.server);
    // Nothing to fix while it works.
    expect(_view(SyncReach.online, SyncState.idle)?.fix, isNull);
    expect(_view(SyncReach.offline, SyncState.idle)?.fix, isNull);
  });

  group('a refused sign-in', () {
    testWidgets('Sign in again scrolls to Server with the sign-in form open', (tester) async {
      await _stopped(tester, _refused);
      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();

      expect(_scrolled(tester), greaterThan(0));
      // The Server heading is at the top, with the form under it.
      expect(tester.getTopLeft(_heading('Server')).dy, lessThan(200));
      expect(_heading('Sign in to cortex.example.com'), findsOneWidget);
    });

    testWidgets('the account is typed in already when known, so the password is focused', (
      tester,
    ) async {
      await _stopped(tester, _refused, user: 'ada@example.com');
      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();

      expect(
        find.byWidgetPredicate(
          (widget) => widget is EditableText && widget.controller.text == 'ada@example.com',
        ),
        findsOneWidget,
      );
      expect(_focused(tester).obscureText, isTrue);
    });

    testWidgets('else the email is what is focused', (tester) async {
      await _stopped(tester, _refused);
      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();

      expect(_focused(tester).obscureText, isFalse);
      expect(_focused(tester).controller.text, isEmpty);
    });

    testWidgets('typing the password signs in, and the form goes', (tester) async {
      final backend = await _stopped(tester, _refused, user: 'ada@example.com');
      await tester.tap(find.text('Sign in again'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byWidgetPredicate((w) => w is EditableText && w.obscureText),
        fakePassword,
      );
      await tester.tap(find.text('Sign in'));
      await tester.pumpAndSettle();

      expect(backend.signIns.map((each) => each.$2), ['ada@example.com']);
      expect(_heading('Sign in to cortex.example.com'), findsNothing);
    });

    testWidgets('with Settings already open it scrolls there too', (tester) async {
      await _stopped(tester, _refused);
      shellWorkspace(tester).openSettings();
      await tester.pumpAndSettle();
      expect(_scrolled(tester), 0);

      shellWorkspace(tester).openSettings(SettingsPart.signIn);
      await tester.pumpAndSettle();
      expect(_scrolled(tester), greaterThan(0));
      expect(_heading('Sign in to cortex.example.com'), findsOneWidget);
    });
  });

  const outOfDate = SyncStatus(
    reach: SyncReach.online,
    state: SyncState.updateRequired,
    lastSynced: 1,
  );

  testWidgets('a server that needs a newer CortexMD lands on About', (tester) async {
    await pumpShell(
      tester,
      backend: FakeBackend(paired: true)..sync = outOfDate,
      updates: UpdateController.new,
    );
    await tester.tap(find.text('See the update'));
    await tester.pumpAndSettle();

    expect(_scrolled(tester), greaterThan(0));
    expect(tester.getTopLeft(_heading('About')).dy, lessThan(900));
    expect(_heading('Sign in to cortex.example.com'), findsNothing);
  });

  testWidgets('without updates, as on a phone, the notice only opens Settings', (tester) async {
    await _stopped(tester, outOfDate);

    expect(find.text('See the update'), findsNothing);
    expect(find.text('Open Settings'), findsOneWidget);
  });

  testWidgets('a failed round lands on Server, with no sign-in form', (tester) async {
    await _stopped(
      tester,
      const SyncStatus(reach: SyncReach.online, state: SyncState.failed, lastSynced: 1),
    );
    await tester.tap(find.byType(SyncFace));
    await tester.pumpAndSettle();

    expect(tester.getTopLeft(_heading('Server')).dy, lessThan(200));
    expect(find.textContaining('Sign in to'), findsNothing);
  });

  testWidgets('Settings from elsewhere opens at the top', (tester) async {
    await _stopped(tester, _refused);
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();

    expect(_scrolled(tester), 0);
  });
}
