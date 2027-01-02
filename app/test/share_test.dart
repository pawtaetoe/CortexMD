// The Share dialog on a Server page: invites from the picker or by email (a guest), levels and
// removal, public links shown once and copied from what the device kept, revoking after a
// confirm, the move preview, and what opening the dialog redraws.
import 'dart:async';

import 'package:cortexmd/src/ui/kit/app_checkbox.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/sharing.dart';
import 'package:cortexmd/src/rust/api/spaces.dart' show SpaceInfo;
import 'package:cortexmd/src/state/share_state.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/chosen_row.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:cortexmd/src/ui/share/share_dialog.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/state/page_actions.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/page/page_menu.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Future<void> _openShare(WidgetTester tester) async {
  shellWorkspace(tester).openPage('server:Team notes.md', 'Team notes');
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Share…'));
  await tester.pumpAndSettle();
}

Finder _inDialog(Finder matching) =>
    find.descendant(of: find.byType(ShareDialog), matching: matching);

const _refused = BridgeError(code: 'UNREACHABLE', message: 'The server is unreachable.');

// Holds back or refuses sharing calls, and keeps what each one asked for.
class _SlowShares extends FakeBackend {
  _SlowShares() : super(paired: true);

  // Who each invite named, by user or email.
  final invited = <String?>[];
  final linkChanges = <LinkChange>[];
  // Awaited by the matching call while set.
  Completer<void>? suggesting;
  Completer<void>? inviting;
  Completer<void>? changing;
  var refusesInvites = false;
  var refusesChanges = false;

  @override
  Future<List<PickPerson>> peopleToPick() async {
    await suggesting?.future;
    return super.peopleToPick();
  }

  @override
  Future<SharedWithPerson> sharePage(
    String path, {
    String? user,
    String? email,
    String? name,
    required String level,
  }) async {
    invited.add(user ?? email);
    await inviting?.future;
    if (refusesInvites) throw _refused;
    return super.sharePage(path, user: user, email: email, name: name, level: level);
  }

  @override
  Future<PublicLink> updateLink(String path, String id, LinkChange change) async {
    linkChanges.add(change);
    await changing?.future;
    if (refusesChanges) throw _refused;
    final old = links[path]!.firstWhere((each) => each.id == id);
    final now = await super.updateLink(path, id, change);
    final named = PublicLink(
      id: now.id,
      level: now.level,
      slug: now.slug,
      name: change.setName ? change.name : old.name,
      scope: now.scope,
      showPreview: now.showPreview,
      password: now.password,
      expiresAt: now.expiresAt,
      createdAt: now.createdAt,
      active: now.active,
      copyable: now.copyable,
    );
    links[path]![links[path]!.indexOf(now)] = named;
    return named;
  }
}

void main() {
  test('the move preview names who loses and gains access and the links that stop', () {
    expect(impactWords(const AccessImpact(losing: [], gaining: [], links: 0)), isNull);
    expect(
      impactWords(const AccessImpact(losing: ['Alice', 'Bob', 'Cy'], gaining: ['Dee'], links: 1)),
      'Alice, Bob and Cy will lose access. Dee will gain access. '
      'Its public link will stop working.',
    );
  });

  group('Share… on a This device page', () {
    Future<FakeBackend> openShare(WidgetTester tester, {required bool paired}) async {
      final fake = await pumpShell(tester, backend: FakeBackend(paired: paired));
      await tester.tap(find.text('Journal'));
      await tester.pumpAndSettle();
      await tester.tap(find.bySemanticsLabel('Page menu'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Share…'));
      await tester.pumpAndSettle();
      expect(find.byType(ShareDialog), findsNothing);
      return fake;
    }

    testDesktop('offers the move to Synced, which only the button makes', (tester) async {
      final fake = await openShare(tester, paired: true);
      expect(find.text('Move this page to Synced to share it?'), findsOneWidget);
      expect(
        find.text(
          'Pages on This device stay on this device, so they can’t be shared. Moving '
          '“Journal” to Synced sends it to your server.',
        ),
        findsOneWidget,
      );
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(fake.pages['local'], contains('Journal.md'));

      await tester.tap(find.bySemanticsLabel('Page menu'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Share…'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Move to Synced'));
      await tester.pumpAndSettle();
      expect(fake.pages['local'], isNot(contains('Journal.md')));
      expect(fake.pages['server'], contains('server:Journal.md'));
    });

    testDesktop('without a server, says it needs one and opens where to set it up', (tester) async {
      final fake = await openShare(tester, paired: false);
      expect(find.text('Sharing needs a server'), findsOneWidget);
      expect(find.text('Set one up in Settings, then move this page to Synced.'), findsOneWidget);
      await tester.tap(find.text('Open Settings'));
      await tester.pumpAndSettle();
      expect(shellWorkspace(tester).tabs.current.value, const SettingsTarget());
      expect(fake.pages['local'], contains('Journal.md'));
    });
  });

  testDesktop('a Server page has Share beside History, which opens the dialog', (tester) async {
    await pumpShell(tester, backend: FakeBackend(paired: true));
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    expect(find.text('Share'), findsNothing);

    await tester.tap(find.text('Team notes'));
    await tester.pumpAndSettle();
    final share = find.widgetWithText(Pressable, 'Share');
    final history = find.bySemanticsLabel('History');
    expect(tester.getTopLeft(share).dx, lessThan(tester.getTopLeft(history).dx));
    await tester.tap(share);
    await tester.pumpAndSettle();
    expect(find.byType(ShareDialog), findsOneWidget);
  });

  testWidgets('Copy link makes the default link and copies it, once', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (
      call,
    ) async {
      if (call.method == 'Clipboard.setData') {
        copied.add((call.arguments as Map)['text'] as String);
      }
      return null;
    });
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await tester.tap(find.text('Team notes'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();

    await tester.ensureVisible(find.text('Copy link'));
    await tester.tap(find.text('Copy link'));
    await tester.pumpAndSettle();

    final made = backend.links['server:Team notes.md']!.single;
    expect(
      [made.level, made.scope, made.password, made.expiresAt],
      ['read', 'anyone', false, null],
    );
    expect(copied, ['https://cortex.example.com/s/team-notes-link-1']);
    expect(find.text('Copied the link. Anyone who has it can read this page.'), findsWidgets);
    // With a link made, the button gives way to the link's own Copy.
    expect(find.text('Copy link'), findsNothing);
  });

  testWidgets('a person picked from the list is invited, and their level changes', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    await _openShare(tester);
    expect(find.text('Only you can open this page.'), findsOneWidget);

    await tester.enterText(_inDialog(find.byType(TextField)), 'grace');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Grace Hopper'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Invite'));
    await tester.pumpAndSettle();

    expect(backend.shares['server:Team notes.md']!.single.user, 'grace');
    expect(find.text('Can view'), findsNWidgets(2));

    await tester.tap(find.text('Can view').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Can edit'));
    await tester.pumpAndSettle();
    expect(backend.shares['server:Team notes.md']!.single.level, 'edit');
  });

  testWidgets('a new email becomes a guest, with an invite link to send when none was emailed', (
    tester,
  ) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    await _openShare(tester);

    await tester.enterText(_inDialog(find.byType(TextField)), 'bo@example.org');
    await tester.pumpAndSettle();
    expect(find.text('Invite bo@example.org'), findsOneWidget);
    await tester.tap(find.text('Invite bo@example.org'));
    await tester.pumpAndSettle();

    expect(backend.shares['server:Team notes.md']!.single.guest, isTrue);
    expect(find.text('Guest'), findsOneWidget);
    expect(find.text('cortexmd://join?code=GUEST-1'), findsOneWidget);
  });

  group('removing a person', () {
    const alan = DirectAccess(
      user: 'alan',
      name: 'Alan',
      email: 'alan@example.com',
      level: 'edit',
      guest: false,
    );

    Future<FakeBackend> openWith(WidgetTester tester, DirectAccess person) async {
      final backend = FakeBackend(paired: true);
      backend.shares['server:Team notes.md'] = [person];
      await pumpShell(tester, backend: backend);
      await _openShare(tester);
      await tester.tap(find.text(levelName(inviteLevels, person.level)).last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Remove'));
      await tester.pumpAndSettle();
      return backend;
    }

    testWidgets('goes at once, and Undo shares the page with them at the same level', (
      tester,
    ) async {
      final backend = await openWith(tester, alan);
      expect(find.text('Remove Alan?'), findsNothing);
      expect(backend.shares['server:Team notes.md'], isEmpty);
      // The notice shows once, above the dialog's backdrop.
      expect(find.text('Removed Alan from this page.'), findsOneWidget);
      expect(find.text('Only you can open this page.'), findsOneWidget);

      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(backend.shares['server:Team notes.md']!.single.user, 'alan');
      expect(backend.shares['server:Team notes.md']!.single.level, 'edit');
      expect(find.text('Can edit'), findsOneWidget);
      expect(find.text('Removed Alan from this page.'), findsNothing);
    });

    testWidgets('can still be undone after the dialog is closed', (tester) async {
      final backend = await openWith(tester, alan);
      await tester.tap(_inDialog(find.byIcon(AppIcons.close)).first);
      await tester.pumpAndSettle();
      expect(find.byType(ShareDialog), findsNothing);

      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(backend.shares['server:Team notes.md']!.single.level, 'edit');
      expect(tester.takeException(), isNull);
    });

    testWidgets('shows in a dialog reopened since, as well as in the page', (tester) async {
      final backend = await openWith(tester, alan);
      await tester.tap(_inDialog(find.byIcon(AppIcons.close)).first);
      await tester.pumpAndSettle();
      await tester.tap(find.bySemanticsLabel('Page menu'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Share…'));
      await tester.pumpAndSettle();
      expect(_inDialog(find.text('Only you can open this page.')), findsOneWidget);

      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(backend.shares['server:Team notes.md']!.single.user, 'alan');
      expect(_inDialog(find.text('Can edit')), findsOneWidget);
      expect(_inDialog(find.text('Only you can open this page.')), findsNothing);
    });

    testWidgets('names a person who has no name by their email', (tester) async {
      await openWith(
        tester,
        const DirectAccess(
          user: 'bo',
          name: '',
          email: 'bo@example.org',
          level: 'view',
          guest: true,
        ),
      );

      expect(find.text('Removed bo@example.org from this page.'), findsWidgets);
    });
  });

  group('the people suggestions', () {
    testWidgets('are said as the arrows move to them, a new guest too, and marked', (tester) async {
      final backend = FakeBackend(paired: true)
        ..pickable.add(
          const PickPerson(name: 'Bo', email: 'bo@example.org.uk', user: 'bo', peer: false),
        );
      await pumpShell(tester, backend: backend);
      await _openShare(tester);
      await tester.enterText(_inDialog(find.byType(TextField)), 'bo@example.org');
      await tester.pumpAndSettle();
      tester.takeAnnouncements();
      bool marked(String name) => tester
          .widget<ChosenBar>(
            find.ancestor(of: find.text(name), matching: find.byType(ChosenBar)).first,
          )
          .chosen;

      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      expect([marked('Bo'), marked('Invite bo@example.org')], [true, false]);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      expect([marked('Bo'), marked('Invite bo@example.org')], [false, true]);
      expect(tester.takeAnnouncements().map((said) => said.message), [
        'Bo, 1 of 2',
        'Invite bo@example.org, 2 of 2',
      ]);
    });

    testWidgets('Down and Up move through them, and Enter takes the one chosen', (tester) async {
      final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
      await _openShare(tester);
      final field = _inDialog(find.byType(TextField));

      // Both names have an a: Grace Hopper first, then Alan Turing.
      await tester.enterText(field, 'a');
      await tester.pumpAndSettle();
      Finder row(String name) =>
          find.ancestor(of: find.text(name), matching: find.byType(Pressable));
      bool selected(String name) => tester.widget<Pressable>(row(name).first).selected;
      expect([selected('Grace Hopper'), selected('Alan Turing')], [false, false]);

      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      expect([selected('Grace Hopper'), selected('Alan Turing')], [true, false]);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      expect([selected('Grace Hopper'), selected('Alan Turing')], [false, true]);
      // Past the last it comes round to the first, and Up goes back the other way.
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      expect(selected('Grace Hopper'), isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
      await tester.pump();
      expect(selected('Alan Turing'), isTrue);

      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(tester.widget<TextField>(field).controller!.text, 'Alan Turing');
      expect(backend.shares, isEmpty);

      await tester.tap(find.text('Invite'));
      await tester.pumpAndSettle();
      expect(backend.shares['server:Team notes.md']!.single.user, 'alan');
    });

    testWidgets('Enter with none chosen invites what was typed', (tester) async {
      final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
      await _openShare(tester);
      await tester.enterText(_inDialog(find.byType(TextField)), 'bo@example.org');
      await tester.pumpAndSettle();

      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();

      expect(backend.shares['server:Team notes.md']!.single.guest, isTrue);
    });

    testWidgets('they are one named list, each row saying whether it is chosen', (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpShell(tester, backend: FakeBackend(paired: true));
      await _openShare(tester);
      await tester.enterText(_inDialog(find.byType(TextField)), 'grace');
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();

      expect(find.bySemanticsLabel('Suggestions'), findsOneWidget);
      expect(
        tester.getSemantics(
          find.ancestor(of: find.text('Grace Hopper'), matching: find.byType(Pressable)),
        ),
        isSemantics(isSelected: true, isButton: true),
      );
      semantics.dispose();
    });
  });

  group('the person invited is the one in the field:', () {
    const page = 'server:Team notes.md';
    final field = _inDialog(find.byType(TextField));

    Future<_SlowShares> open(WidgetTester tester, {void Function(_SlowShares)? setup}) async {
      final backend = _SlowShares();
      setup?.call(backend);
      await pumpShell(tester, backend: backend);
      await _openShare(tester);
      return backend;
    }

    Future<void> type(WidgetTester tester, String text) async {
      await tester.enterText(field, text);
      await tester.pumpAndSettle();
    }

    Future<void> pickGrace(WidgetTester tester) async {
      await type(tester, 'gra');
      await tester.tap(find.text('Grace Hopper'));
      await tester.pumpAndSettle();
    }

    // Enter leaves the field, so the next one needs it focused again.
    Future<void> enter(WidgetTester tester) async {
      await tester.showKeyboard(field);
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
    }

    String shown(WidgetTester tester) => tester.widget<TextField>(field).controller!.text;

    testWidgets('an address typed over a pick brings suggestions and is the one invited', (
      tester,
    ) async {
      final backend = await open(tester);
      await pickGrace(tester);
      await type(tester, 'alan@example.com');
      expect(find.text('Alan Turing'), findsOneWidget);

      await tester.tap(find.text('Invite'));
      await tester.pumpAndSettle();
      expect(backend.shares[page]!.single.user, 'alan');
    });

    testWidgets('Enter on a new address typed over a pick makes that guest', (tester) async {
      final backend = await open(tester);
      await pickGrace(tester);
      await type(tester, 'bo@example.org');
      expect(find.text('Invite bo@example.org'), findsOneWidget);

      await enter(tester);
      expect(backend.invited, ['bo@example.org']);
      expect(backend.shares[page]!.single.guest, isTrue);
    });

    testWidgets('part of a name typed over a pick invites nobody', (tester) async {
      final backend = await open(tester);
      await pickGrace(tester);
      await type(tester, 'Grace Hop');

      await enter(tester);
      await tester.tap(find.text('Invite'));
      await tester.pumpAndSettle();
      expect(backend.invited, isEmpty);
      expect(find.text('Pick someone from the list, or type their email address.'), findsOneWidget);
    });

    testWidgets('a space typed after a pick keeps it', (tester) async {
      final backend = await open(tester);
      await pickGrace(tester);
      await type(tester, 'Grace Hopper ');

      await enter(tester);
      expect(backend.invited, ['grace']);
    });

    testWidgets('a known address in capitals with spaces round it is that person’s', (
      tester,
    ) async {
      final backend = await open(tester);
      await pickGrace(tester);
      await type(tester, '  Alan@Example.COM ');
      expect(find.text('Alan Turing'), findsOneWidget);
      expect(find.textContaining('Invite Alan'), findsNothing);

      // The server ignores capitals in an address, so it finds Alan.
      await enter(tester);
      expect(backend.invited, ['Alan@Example.COM']);
    });

    testWidgets('of two people with one name, the field shows the picked one’s address', (
      tester,
    ) async {
      final backend = await open(
        tester,
        setup: (backend) => backend.pickable.add(
          const PickPerson(
            name: 'alan turing',
            email: 'alan@example.org',
            user: 'alan-2',
            peer: false,
          ),
        ),
      );
      await type(tester, 'alan');
      await tester.tap(find.text('alan@example.org'));
      await tester.pumpAndSettle();
      expect(shown(tester), 'alan@example.org');

      await tester.tap(find.text('Invite'));
      await tester.pumpAndSettle();
      expect(backend.invited, ['alan-2']);
    });

    testWidgets('someone named as another’s address is shown by their own', (tester) async {
      final backend = await open(
        tester,
        setup: (backend) => backend.pickable.add(
          const PickPerson(
            name: 'alan@example.com',
            email: 'mallory@example.org',
            user: 'mallory',
            peer: false,
          ),
        ),
      );
      await type(tester, 'mallory');
      await tester.tap(find.text('mallory@example.org'));
      await tester.pumpAndSettle();
      expect(shown(tester), 'mallory@example.org');

      await enter(tester);
      expect(backend.invited, ['mallory']);
    });

    testWidgets('an address invited before the suggestions load goes to that address', (
      tester,
    ) async {
      final people = Completer<void>();
      final backend = await open(tester, setup: (backend) => backend.suggesting = people);
      await type(tester, 'alan@example.com');
      await tester.tap(find.text('Invite'));
      await tester.pumpAndSettle();
      expect(backend.shares[page]!.single.user, 'alan');

      people.complete();
      await tester.pumpAndSettle();
      expect(backend.invited, ['alan@example.com']);
    });

    testWidgets('suggestions arriving late don’t move the arrows’ choice to someone else', (
      tester,
    ) async {
      final people = Completer<void>();
      final backend = await open(
        tester,
        setup: (backend) {
          backend.suggesting = people;
          backend.pickable.add(
            const PickPerson(name: 'Val', email: 'val@example.org', user: 'val', peer: false),
          );
        },
      );
      await type(tester, 'al@example.org');
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();

      people.complete();
      await tester.pumpAndSettle();
      expect(find.text('Val'), findsOneWidget);
      await enter(tester);
      expect(backend.invited, ['al@example.org']);
    });

    testWidgets('a second Enter or press while an invite is out sends nothing more', (
      tester,
    ) async {
      final inviting = Completer<void>();
      final backend = await open(tester, setup: (backend) => backend.inviting = inviting);
      await type(tester, 'bo@example.org');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pump();
      await tester.tap(find.text('Invite'));
      await tester.tap(find.text('Invite bo@example.org'));

      inviting.complete();
      await tester.pumpAndSettle();
      expect(backend.invited, ['bo@example.org']);
      // A second invite would find the guest there and take this link away.
      expect(find.text('cortexmd://join?code=GUEST-1'), findsOneWidget);
    });

    testWidgets('Enter once the invite is sent and the field is empty does nothing', (
      tester,
    ) async {
      final backend = await open(tester);
      await pickGrace(tester);
      await enter(tester);
      await enter(tester);
      expect(backend.invited, ['grace']);
      expect(find.textContaining('Pick someone from the list'), findsNothing);
    });

    testWidgets('a name typed while an invite is out stays, and isn’t the one invited', (
      tester,
    ) async {
      final inviting = Completer<void>();
      final backend = await open(tester, setup: (backend) => backend.inviting = inviting);
      await pickGrace(tester);
      await tester.tap(find.text('Invite'));
      await tester.pump();
      await tester.enterText(field, 'alan@example.com');
      inviting.complete();
      await tester.pumpAndSettle();

      expect(backend.shares[page]!.single.user, 'grace');
      expect(shown(tester), 'alan@example.com');
      await enter(tester);
      expect(backend.invited, ['grace', 'alan@example.com']);
    });

    testWidgets('a refused invite keeps the pick for another try', (tester) async {
      final backend = await open(tester, setup: (backend) => backend.refusesInvites = true);
      await pickGrace(tester);
      await enter(tester);
      expect(find.text('Couldn’t share the page. The server is unreachable.'), findsOneWidget);
      expect(shown(tester), 'Grace Hopper');

      backend.refusesInvites = false;
      await enter(tester);
      expect(backend.shares[page]!.single.user, 'grace');
    });
  });

  group('a link’s Done', () {
    const page = 'server:Team notes.md';

    PublicLink link({String scope = 'anyone', String? name}) => PublicLink(
      id: 'link-1',
      level: 'read',
      slug: 'team-notes',
      name: name,
      scope: scope,
      showPreview: false,
      password: false,
      createdAt: 1765180800,
      active: true,
      copyable: true,
    );

    Future<_SlowShares> open(
      WidgetTester tester,
      PublicLink link, {
      Size size = const Size(1440, 900),
    }) async {
      final backend = _SlowShares()..links[page] = [link];
      await pumpShell(tester, backend: backend, size: size);
      await _openShare(tester);
      return backend;
    }

    Future<void> press(WidgetTester tester, String label) async {
      final button = _inDialog(find.widgetWithText(LabelButton, label));
      await tester.ensureVisible(button);
      await tester.tap(button);
      await tester.pumpAndSettle();
    }

    Finder field(String label) => _inDialog(
      find.descendant(
        of: find.widgetWithText(SettingsField, label),
        matching: find.byType(TextField),
      ),
    );

    Future<void> type(WidgetTester tester, String label, String text) async {
      await tester.ensureVisible(field(label));
      await tester.enterText(field(label), text);
      await tester.pump();
    }

    String typed(WidgetTester tester, String label) =>
        tester.widget<TextField>(field(label)).controller!.text;

    const password = 'Password (optional)';
    const name = 'Custom name (optional)';
    const why = 'Couldn’t change the link. The server is unreachable.';

    testWidgets('sets a password typed but not set, then closes', (tester) async {
      final backend = await open(tester, link());
      await press(tester, 'Settings');
      await type(tester, password, 'correct horse');
      await press(tester, 'Done');

      expect(backend.linkChanges.single.password, 'correct horse');
      expect(backend.links[page]!.single.password, isTrue);
      expect(find.text('Anyone with the link, password'), findsOneWidget);
      expect(find.text('Settings').hitTestable(), findsWidgets);
      expect(field('New password'), findsNothing);
      // Opened again, the field doesn't hold the password that was set.
      await press(tester, 'Settings');
      expect(typed(tester, 'New password'), isEmpty);
    });

    testWidgets('refused, stays open with the password typed and says why', (tester) async {
      final backend = await open(tester, link());
      backend.refusesChanges = true;
      await press(tester, 'Settings');
      await type(tester, password, 'correct horse');
      await press(tester, 'Done');

      expect(find.text(why), findsOneWidget);
      expect(typed(tester, password), 'correct horse');

      backend.refusesChanges = false;
      await press(tester, 'Done');
      expect(backend.links[page]!.single.password, isTrue);
      expect(find.text(why), findsNothing);
    });

    testWidgets('refused below the fold, scrolls to the reason', (tester) async {
      final backend = await open(tester, link(), size: const Size(1440, 500));
      backend.refusesChanges = true;
      await press(tester, 'Settings');
      await type(tester, password, 'correct horse');
      await press(tester, 'Set');
      expect(find.text(why).hitTestable(), findsOneWidget);
    });

    testWidgets('saves a changed name, with a password typed beside it', (tester) async {
      final backend = await open(tester, link(scope: 'invited', name: 'old-plan'));
      await press(tester, 'Settings');
      await type(tester, name, ' q4-plan ');
      await type(tester, password, 'correct horse');
      await press(tester, 'Done');

      final change = backend.linkChanges.single;
      expect(
        [change.setName, change.name, change.setPassword, change.password],
        [true, 'q4-plan', true, 'correct horse'],
      );
      expect(find.text('Read only, q4-plan'), findsOneWidget);
      expect(field(name), findsNothing);
    });

    testWidgets('a name typed is asked about as the dialog closes, until it is saved', (
      tester,
    ) async {
      await open(tester, link(scope: 'invited', name: 'old-plan'));
      await press(tester, 'Settings');
      await type(tester, name, 'q4-plan');
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Keep editing'));
      await tester.pumpAndSettle();

      await press(tester, 'Save name');
      expect(typed(tester, name), 'q4-plan');
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byType(ShareDialog), findsNothing);
    });

    testWidgets('takes a name away when its field was emptied', (tester) async {
      final backend = await open(tester, link(scope: 'invited', name: 'old-plan'));
      await press(tester, 'Settings');
      await type(tester, name, '');
      await press(tester, 'Done');
      expect(backend.links[page]!.single.name, isNull);
      expect(backend.linkChanges.single.setPassword, isFalse);
    });

    testWidgets('with nothing typed closes at once and changes nothing', (tester) async {
      final backend = await open(tester, link(scope: 'invited', name: 'old-plan'));
      await press(tester, 'Settings');
      await press(tester, 'Done');
      expect(backend.linkChanges, isEmpty);
      expect(field(name), findsNothing);
    });

    testWidgets('doesn’t put back a name changed elsewhere', (tester) async {
      final backend = await open(tester, link(scope: 'invited', name: 'old-plan'));
      await press(tester, 'Settings');
      backend.links[page] = [link(scope: 'invited', name: 'new-plan')];
      await type(tester, password, 'correct horse');
      await press(tester, 'Set');
      expect(typed(tester, name), 'new-plan');

      await press(tester, 'Done');
      expect(backend.linkChanges, hasLength(1));
      expect(backend.links[page]!.single.name, 'new-plan');
    });

    testWidgets('is busy while it saves, and keeps a password typed meanwhile', (tester) async {
      final backend = await open(tester, link());
      final changing = backend.changing = Completer<void>();
      await press(tester, 'Settings');
      await type(tester, password, 'correct horse');
      final done = _inDialog(find.widgetWithText(LabelButton, 'Done'));
      await tester.ensureVisible(done);
      await tester.tap(done);
      await tester.pump();
      expect(tester.widget<LabelButton>(done).busy, isTrue);
      await tester.tap(done);
      await tester.enterText(field(password), 'battery staple');

      changing.complete();
      await tester.pumpAndSettle();
      expect(backend.linkChanges.single.password, 'correct horse');
      expect(typed(tester, 'New password'), 'battery staple');
      await press(tester, 'Done');
      expect(backend.linkChanges.last.password, 'battery staple');
    });

    testWidgets('is not Set: that empties the field only once the server took it', (tester) async {
      final backend = await open(tester, link());
      backend.refusesChanges = true;
      await press(tester, 'Settings');
      await type(tester, password, 'correct horse');
      await press(tester, 'Set');
      expect(find.text(why), findsOneWidget);
      expect(typed(tester, password), 'correct horse');

      backend.refusesChanges = false;
      await press(tester, 'Set');
      expect(backend.links[page]!.single.password, isTrue);
      expect(typed(tester, 'New password'), isEmpty);
    });
  });

  testWidgets('a level button says whether its menu is open, and shows no triangle', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await pumpShell(tester, backend: FakeBackend(paired: true));
    await _openShare(tester);
    final level = find.widgetWithText(LabelButton, 'Can view');

    expect(find.textContaining('▾'), findsNothing);
    expect(find.descendant(of: level, matching: find.byIcon(AppIcons.dropdown)), findsOneWidget);
    expect(
      tester.getSemantics(level),
      isSemantics(isButton: true, hasExpandedState: true, isExpanded: false),
    );

    await tester.tap(level);
    await tester.pump();
    expect(tester.widget<LabelButton>(level).expanded, isTrue);
    await tester.tap(find.text('Can edit'));
    await tester.pumpAndSettle();
    expect(
      tester.widget<LabelButton>(find.widgetWithText(LabelButton, 'Can edit')).expanded,
      isFalse,
    );
    semantics.dispose();
  });

  group('a link’s preview', () {
    Future<void> openLinkSettings(WidgetTester tester) async {
      await tester.tap(find.text('New link'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Make link'));
      await tester.tap(find.text('Make link'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(_inDialog(find.text('Settings')));
      await tester.tap(_inDialog(find.text('Settings')));
      await tester.pumpAndSettle();
    }

    final label = find.textContaining('Show preview');

    testWidgets('is switched by tapping its words as well as the box', (tester) async {
      final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
      await _openShare(tester);
      await openLinkSettings(tester);
      await tester.ensureVisible(label);
      expect(tester.widget<AppCheckboxRow>(find.byType(AppCheckboxRow)).value, isFalse);

      await tester.tap(label);
      await tester.pumpAndSettle();
      expect(backend.links['server:Team notes.md']!.single.showPreview, isTrue);
      expect(tester.widget<AppCheckboxRow>(find.byType(AppCheckboxRow)).value, isTrue);

      await tester.tap(find.byType(AppCheckboxRow));
      await tester.pumpAndSettle();
      expect(backend.links['server:Team notes.md']!.single.showPreview, isFalse);
    });

    testWidgets('is one control for screen readers, saying whether it is on', (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpShell(tester, backend: FakeBackend(paired: true));
      await _openShare(tester);
      await openLinkSettings(tester);
      await tester.ensureVisible(label);

      final row = find.bySemanticsLabel(RegExp('^Show preview'));
      expect(row, findsOneWidget);
      expect(
        tester.getSemantics(row),
        isSemantics(isButton: true, hasCheckedState: true, isChecked: false),
      );
      await tester.tap(label);
      await tester.pumpAndSettle();
      expect(
        tester.getSemantics(find.bySemanticsLabel(RegExp('^Show preview'))),
        isSemantics(isButton: true, hasCheckedState: true, isChecked: true),
      );
      semantics.dispose();
    });
  });

  group('a link choice', () {
    Future<void> pumpChoice(WidgetTester tester, Size size) async {
      tester.view
        ..physicalSize = size
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: LinkChoice<String>(
              label: 'Link level',
              values: const [('read', 'Read only'), ('write', 'Can edit')],
              chosen: 'read',
              onChosen: (_) {},
            ),
          ),
        ),
      );
    }

    testWidgets('puts its name above the button on a phone', (tester) async {
      await pumpChoice(tester, const Size(390, 844));
      expect(
        tester.getTopLeft(find.text('Read only')).dy,
        greaterThan(tester.getBottomLeft(find.text('Link level')).dy),
      );
    });

    testWidgets('keeps its name in a fixed column beside the button on a computer', (tester) async {
      await pumpChoice(tester, const Size(1440, 900));
      expect(
        tester.getCenter(find.text('Link level')).dy,
        closeTo(tester.getCenter(find.text('Read only')).dy, 1),
      );
      expect(
        tester.getTopLeft(find.byType(LabelButton)).dx -
            tester.getTopLeft(find.text('Link level')).dx,
        150,
      );
    });
  });

  testWidgets('a new link shows its address once; Copy then uses the kept one', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (
      call,
    ) async {
      if (call.method == 'Clipboard.setData') {
        copied.add((call.arguments as Map)['text'] as String);
      }
      return null;
    });
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await _openShare(tester);

    await tester.tap(find.text('New link'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Read only'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Read and comment'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Never'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('7 days'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Make link'));
    await tester.tap(find.text('Make link'));
    await tester.pumpAndSettle();

    const url = 'https://cortex.example.com/s/team-notes-link-1';
    expect(find.text(url), findsOneWidget);
    expect(backend.links['server:Team notes.md']!.single.level, 'comment');
    expect(backend.links['server:Team notes.md']!.single.expiresAt, isNotNull);

    // Closed and opened again, the address is gone; Copy asks the device for it.
    await tester.tap(_inDialog(find.byIcon(AppIcons.close)));
    await tester.pumpAndSettle();
    expect(find.byType(ShareDialog), findsNothing);
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Share…'));
    await tester.pumpAndSettle();
    expect(find.text(url), findsNothing);
    await tester.tap(_inDialog(find.text('Copy')));
    await tester.pumpAndSettle();
    expect(copied, ['https://cortex.example.com/s/team-notes-link-1']);
  });

  testWidgets('Revoke asks first, then the link goes', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    await _openShare(tester);
    await tester.tap(find.text('New link'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Make link'));
    await tester.tap(find.text('Make link'));
    await tester.pumpAndSettle();

    await tester.ensureVisible(_inDialog(find.text('Settings')));
    await tester.tap(_inDialog(find.text('Settings')));
    await tester.pumpAndSettle();
    await tester.ensureVisible(_inDialog(find.text('Revoke')));
    await tester.tap(_inDialog(find.text('Revoke')));
    await tester.pumpAndSettle();
    expect(find.text('Revoke this link?'), findsOneWidget);
    await tester.tap(find.text('Revoke').last);
    await tester.pumpAndSettle();

    expect(backend.links['server:Team notes.md'], isEmpty);
    expect(find.textContaining('cortex.example.com/s/'), findsNothing);
  });

  testWidgets('without public links on the server the dialog says why', (tester) async {
    await pumpShell(tester, backend: FakeBackend(paired: true)..linksAvailable = false);
    await _openShare(tester);
    expect(find.textContaining('Public links need your server reachable'), findsOneWidget);
    expect(find.text('New link'), findsNothing);
  });

  testWidgets('moving a shared page to Local asks first, naming who loses access', (tester) async {
    final backend = FakeBackend(paired: true)
      ..impact = const AccessImpact(losing: ['Grace Hopper'], gaining: [], links: 2);
    await pumpShell(tester, backend: backend);
    final workspace = shellWorkspace(tester);

    final moving = workspace.movePage('server:Roadmap.md', side: 'local');
    await tester.pumpAndSettle();
    expect(
      find.text('Grace Hopper will lose access. Its 2 public links will stop working.'),
      findsOneWidget,
    );
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    await moving;

    expect(backend.pages['server']!.containsKey('server:Roadmap.md'), isTrue);
  });

  for (final (losing, links, lost) in [
    (<String>[], 0, ''),
    (['Grace Hopper'], 0, ' Grace Hopper can no longer open it.'),
    (<String>[], 1, ' Anyone with its public link can no longer open it.'),
    (
      ['Ada', 'Bob', 'Cy', 'Dee'],
      2,
      ' Ada, Bob, 2 others and anyone with its public link can no longer open it.',
    ),
  ]) {
    testWidgets('a page in the Bin names who loses it: ${losing.length}, $links links', (
      tester,
    ) async {
      final backend = FakeBackend(paired: true)
        ..impact = AccessImpact(losing: losing, gaining: [], links: links);
      await pumpShell(tester, backend: backend);
      await shellWorkspace(tester).binPage('server:Roadmap.md');
      await tester.pump();
      expect(find.text('Moved Roadmap to the Bin.$lost'), findsOneWidget);
      await tester.pumpAndSettle();
    });
  }

  for (final (members, lost) in [
    (1, ''),
    (2, ' The other members of Team can no longer open it.'),
  ]) {
    testWidgets('a space’s page in the Bin says who loses it, of $members', (tester) async {
      final backend = FakeBackend(paired: true)
        ..pages['space:team'] = {'space:team:Plans.md': 'Plans'}
        ..spaceList.add(
          SpaceInfo(
            slug: 'team',
            name: 'Team',
            role: 'editor',
            agents: 'read_write',
            archived: false,
            members: members,
            repos: const [],
          ),
        );
      await pumpShell(tester, backend: backend);
      await shellWorkspace(tester).binPage('space:team:Plans.md');
      await tester.pump();
      expect(find.text('Moved Plans to the Bin.$lost'), findsOneWidget);
      await tester.pumpAndSettle();
    });
  }

  testWidgets('a page shared with the user says how to leave the share', (tester) async {
    await pumpShell(tester, backend: FakeBackend(paired: true));
    final context = tester.element(find.byType(TabStrip));
    // Among the quiet lines that end the menu.
    List<String> notes(String path) =>
        (pageMenu(context, shellWorkspace(tester), path).last! as MenuNote).lines;
    const words = 'To leave this share, ask its owner to remove you.';
    expect(notes('shared:acme:acme.md'), contains(words));
    expect(notes('server:Roadmap.md'), isNot(contains(words)));
  });

  testWidgets('opening the dialog redraws neither the sidebar, the tabs nor the page', (
    tester,
  ) async {
    await pumpShell(tester, backend: FakeBackend(paired: true));
    await tester.tap(find.text('Team notes'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();

    final counts = BuildCounts()..start();
    await tester.tap(find.text('Share…'));
    await tester.pumpAndSettle();
    counts.stop();

    expect(find.byType(ShareDialog), findsOneWidget);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(TabStrip), 0);
    expect(counts.of(MainArea), 0);
  });
}
