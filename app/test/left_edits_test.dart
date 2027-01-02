// The question before a sign-in or a new server address leaves unsynced edits in spaces behind,
// over fakes.
import 'package:cortexmd/src/rust/api/settings.dart';
import 'package:cortexmd/src/ui/join_sheet.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/left_edits.dart';
import 'package:cortexmd/src/state/settings_part.dart';
import 'package:cortexmd/src/ui/settings/server_sign_in.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _old = 'https://old.example.com';
const _new = 'https://new.example.com';
const _invite = 'cortexmd://join?server=https%3A%2F%2Fnew.example.com&code=INVITE-1';
const _deviceLink =
    'cortexmd://join?server=https%3A%2F%2Fnew.example.com&code=K7QDM-2XPWB&device=1';
const _phone = Size(390, 844);

LeftEdits _edits({
  List<String> places = const ['Team', 'Design'],
  int pages = 3,
  String nextUrl = _old,
  String? nextUser = 'bob',
}) => LeftEdits(
  user: 'ada',
  url: _old,
  places: places,
  pages: pages,
  nextUrl: nextUrl,
  nextUser: nextUser,
);

Finder _field(String label) => find.descendant(
  of: find.ancestor(of: find.text(label), matching: find.byType(SettingsField)),
  matching: find.byType(TextField),
);

// The button that asked keeps spinning under the question, so nothing ever settles.
Future<void> _pass(WidgetTester tester) async {
  for (var step = 0; step < 4; step++) {
    await tester.pump(const Duration(milliseconds: 300));
  }
}

Future<void> _tapShown(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await _pass(tester);
  await tester.tap(target);
  await _pass(tester);
}

Future<void> _openServer(WidgetTester tester) async {
  shellWorkspace(tester).openSettings(SettingsPart.server);
  await _pass(tester);
}

// Signed out at the old server; the next to sign in, with a password, is asked about `edits`.
Future<FakeBackend> _signIn(WidgetTester tester, LeftEdits? edits) async {
  final fake = FakeBackend()
    ..serverUrl = _old
    ..leaving = edits;
  await pumpShell(tester, backend: fake);
  await _openServer(tester);
  await _tapShown(tester, find.text('Continue'));
  final form = find.byType(ServerSignIn);
  final email = find.descendant(of: form, matching: _field('Email'));
  await tester.enterText(email, 'bob@example.com');
  await tester.enterText(_field('Password'), fakePassword);
  await _tapShown(tester, find.text('Sign in'));
  return fake;
}

// Signed in at the old server, then another address saved.
Future<FakeBackend> _newAddress(WidgetTester tester) async {
  final fake = FakeBackend(paired: true)
    ..serverUrl = _old
    ..leaving = _edits(nextUrl: _new, nextUser: null);
  await pumpShell(tester, backend: fake);
  await _openServer(tester);
  await tester.enterText(_field('Server address'), _new);
  await _tapShown(tester, find.text('Save'));
  return fake;
}

Future<FakeBackend> _join(WidgetTester tester, String link) async {
  final fake = FakeBackend(paired: true)
    ..serverUrl = _old
    ..leaving = _edits(nextUrl: _new);
  fake.people.joinLinkArrived(link);
  await pumpShell(tester, backend: fake);
  return fake;
}

void main() {
  testWidgets('signing in as someone else names the edits, and Cancel changes nothing', (
    tester,
  ) async {
    final fake = await _signIn(tester, _edits());

    expect(find.text('Sign in as bob?'), findsOneWidget);
    expect(
      find.text(
        'ada has unsynced edits on 3 pages in Team and Design. If you go on, CortexMD stops '
        'showing those edits, even after ada signs in again. Nothing is deleted: their files stay '
        'on this device.\n\n'
        'To sync them first, cancel, then go online signed in as ada and answer any question '
        'about these pages.',
      ),
      findsOneWidget,
    );

    await _tapShown(tester, find.text('Cancel'));
    expect(fake.answers, [false]);
    expect(fake.signIns, isEmpty);
    expect(find.text('Sign in to old.example.com'), findsOneWidget);
  });

  testWidgets('Sign in anyway signs in', (tester) async {
    final fake = await _signIn(tester, _edits());
    await _tapShown(tester, find.text('Sign in anyway'));
    expect(fake.answers, [true]);
    expect(fake.signIns.single.$2, 'bob@example.com');
    expect(find.text('Connected as ada'), findsOneWidget);
  });

  testWidgets('with nothing left behind, no question', (tester) async {
    final fake = await _signIn(tester, null);
    expect(find.text('Sign in anyway'), findsNothing);
    expect(fake.answers, isEmpty);
    expect(fake.signIns, hasLength(1));
  });

  testWidgets('one page in one space reads as one', (tester) async {
    await _signIn(tester, _edits(places: ['Team'], pages: 1));
    expect(find.textContaining('ada has unsynced edits on 1 page in Team. '), findsOneWidget);
  });

  testWidgets('many spaces are counted, and pages that can’t be read may have edits', (
    tester,
  ) async {
    await _signIn(tester, _edits(places: ['Team', 'Design', 'Books', 'Trips'], pages: 0));
    expect(
      find.textContaining('ada may have unsynced edits in Team, Design and 2 more. '),
      findsOneWidget,
    );
  });

  testWidgets('another address asks before it is saved, and Cancel puts the old one back', (
    tester,
  ) async {
    final fake = await _newAddress(tester);
    expect(find.text('Switch to new.example.com?'), findsOneWidget);
    expect(find.textContaining('signed in as ada at old.example.com and answer'), findsOneWidget);

    await _tapShown(tester, find.text('Cancel'));
    expect(fake.serverUrl, _old);
    expect(tester.widget<TextField>(_field('Server address')).controller!.text, _old);
    expect(find.text('Server address saved.'), findsNothing);
  });

  testWidgets('Switch anyway saves the new address', (tester) async {
    final fake = await _newAddress(tester);
    await _tapShown(tester, find.text('Switch anyway'));
    expect(fake.serverUrl, _new);
    expect(find.text('Server address saved.'), findsOneWidget);
  });

  testWidgets('an invite to another server asks, and Cancel says the password is kept', (
    tester,
  ) async {
    final fake = await _join(tester, _invite);
    await tester.enterText(_field('Choose a password'), fakePassword);
    await _tapShown(tester, find.text('Join'));
    expect(find.text('Sign in to new.example.com?'), findsOneWidget);

    await _tapShown(tester, find.text('Cancel').last);
    expect(fake.serverUrl, _old);
    expect(find.byType(JoinSheet), findsNothing);
    expect(
      find.text(
        'Not signed in. Your password for new.example.com is saved, so sign in there with it when '
        'you’re ready.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('a device link asks, and Cancel says the code is used up', (tester) async {
    final fake = await _join(tester, _deviceLink);
    await _tapShown(tester, find.text('Sign in'));
    await _tapShown(tester, find.text('Cancel').last);
    expect(fake.answers, [false]);
    expect(find.textContaining('Not signed in. That code is used up'), findsOneWidget);
  });

  testWidgets('a link goes on to sign in', (tester) async {
    final fake = await _join(tester, _deviceLink);
    await _tapShown(tester, find.text('Sign in'));
    await _tapShown(tester, find.text('Sign in anyway'));
    expect(fake.serverUrl, _new);
    expect(find.byType(JoinSheet), findsNothing);
  });

  for (final scale in [1.0, 3.0]) {
    testWidgets('on a phone at ${(scale * 100).toInt()}% text it scrolls and nothing is cut', (
      tester,
    ) async {
      final fake = FakeBackend()
        ..leaving = _edits(places: ['Team planning and long-term research', 'Design', 'Books']);
      await pumpShell(tester, backend: fake, size: _phone);
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final asked = askAboutLeftEdits(
        tester.element(find.byType(Shell)),
        fake,
        fake.setServer(enabled: true, url: _new),
      );
      await _pass(tester);
      // The shell under the question has its own large-text tests.
      tester.takeException();
      final question = find.byType(PanelCard);
      expect(tester.getRect(question).width, _phone.width);
      for (final words in find.descendant(of: question, matching: find.byType(Text)).evaluate()) {
        final box = words.renderObject! as RenderBox;
        final left = box.localToGlobal(Offset.zero).dx;
        expect(left, greaterThanOrEqualTo(0));
        expect(left + box.size.width, lessThanOrEqualTo(_phone.width));
      }
      await _tapShown(tester, find.text('Sign in anyway'));
      expect((await asked)?.url, _new);
    }, variant: TargetPlatformVariant.mobile());
  }
}
