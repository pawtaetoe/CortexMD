// Join links, the account's sections, Share with, Settings → Advanced, Import from Notion and the
// sidebar's shared marks, over fakes.
import 'dart:async';

import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/app_switch.dart';
import 'package:cortexmd/src/rust/api/sharing.dart';
import 'package:cortexmd/src/ui/github/issues_view.dart';
import 'package:cortexmd/src/ui/join_sheet.dart';
import 'package:cortexmd/src/ui/kit/notice_layer.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/settings/advanced_settings.dart';
import 'package:cortexmd/src/ui/settings/server_sign_in.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _invite = 'cortexmd://join?server=https%3A%2F%2Fcortex.example.com&code=INVITE-1';

// The text field under the label `label` in Settings.
Finder _field(String label) => find.descendant(
  of: find.ancestor(of: find.text(label), matching: find.byType(SettingsField)),
  matching: find.byType(TextField),
);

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

Future<void> _openAdvanced(WidgetTester tester) async {
  await _scrollTo(tester, find.text('Advanced'));
  await _tapShown(tester, find.text('Advanced'));
}

Future<void> _tapShown(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pumpAndSettle();
  await tester.tap(target);
  await tester.pumpAndSettle();
}

void main() {
  group('Join links', () {
    testWidgets('an invite asks for a password to choose, then signs in', (tester) async {
      final fake = FakeBackend()..paired = false;
      fake.people.joinLinkArrived(_invite);
      await pumpShell(tester, backend: fake);
      await tester.pumpAndSettle();

      expect(find.text('Join cortex.example.com?'), findsOneWidget);
      // The code stays out of sight; the password is what the person types.
      expect(find.text('INVITE-1'), findsNothing);
      await tester.tap(find.text('Join'));
      await tester.pumpAndSettle();
      expect(find.text('Choose a password first.'), findsOneWidget);

      final password = _field('Choose a password');
      expect(tester.widget<TextField>(password).autofillHints, [AutofillHints.newPassword]);
      await tester.enterText(password, 'short');
      await tester.tap(find.text('Join'));
      await tester.pumpAndSettle();
      expect(find.text('Use at least 8 characters for the password.'), findsOneWidget);
      expect(fake.people.joins, isEmpty);

      await tester.enterText(password, fakePassword);
      await tester.tap(find.text('Join'));
      await tester.pumpAndSettle();
      expect(fake.people.joins.single.$1, 'https://cortex.example.com');
      expect(find.byType(JoinSheet), findsNothing);
      expect(
        find.text('Joined cortex.example.com. Its pages show in the sidebar.'),
        findsOneWidget,
      );
    });

    testWidgets('a reset link asks for a new password', (tester) async {
      final fake = FakeBackend()..paired = false;
      fake.people.joinLinkArrived('$_invite&reset=1');
      await pumpShell(tester, backend: fake);
      await tester.pumpAndSettle();

      expect(find.text('Choose a new password'), findsOneWidget);
      await tester.enterText(_field('New password'), fakePassword);
      await tester.tap(find.text('Save and sign in'));
      await tester.pumpAndSettle();
      expect(fake.people.joins, hasLength(1));
      expect(
        find.text('Password changed. You’re signed in to cortex.example.com.'),
        findsOneWidget,
      );
    });

    testWidgets('a used invite says so in the sheet and changes nothing', (tester) async {
      final fake = FakeBackend()..paired = false;
      fake.people.joinLinkArrived(_invite.replaceFirst('INVITE-1', 'USED'));
      await pumpShell(tester, backend: fake);
      await tester.pumpAndSettle();

      await tester.enterText(_field('Choose a password'), fakePassword);
      await tester.tap(find.text('Join'));
      await tester.pumpAndSettle();
      expect(
        find.text('That link isn’t valid anymore: it was used or has expired. Ask for a new one.'),
        findsOneWidget,
      );
      expect(fake.paired, isFalse);
    });

    testWidgets('joining another server warns that this one stops syncing', (tester) async {
      final fake = FakeBackend(paired: true)..serverUrl = 'https://old.example.com';
      fake.people.joinLinkArrived(_invite);
      await pumpShell(tester, backend: fake);
      await tester.pumpAndSettle();
      expect(
        find.text(
          'This device stops syncing with old.example.com. Its pages there stay on that server.',
        ),
        findsOneWidget,
      );
      // The warning takes the palette's attention colour, not a fixed amber.
      final warning = tester.widget<Icon>(find.byIcon(AppIcons.warning));
      expect(warning.color, Palette.light.attention);
    });

    testWidgets('an invite link pasted as the address turns Continue into Join…', (tester) async {
      final fake = FakeBackend()
        ..paired = false
        ..serverUrl = 'https://cortex.example.com';
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);

      await tester.enterText(_field('Server address'), _invite);
      await tester.pump();
      await tester.tap(find.text('Join…'));
      await tester.pumpAndSettle();
      expect(find.text('Join cortex.example.com?'), findsOneWidget);
    });
  });

  group('Account', () {
    testWidgets('Forgot password emails a reset link to the address typed', (tester) async {
      final fake = FakeBackend()
        ..paired = false
        ..serverUrl = 'https://cortex.example.com';
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      await _tapShown(tester, find.text('Continue'));

      await tester.enterText(
        find.descendant(of: find.byType(ServerSignIn), matching: _field('Email')),
        'ada@example.com',
      );
      await _tapShown(tester, find.text('Forgot password?'));
      await _tapShown(tester, find.text('Email me a link'));
      expect(fake.people.emailed, ['ada@example.com']);
      expect(
        find.text(
          'If ada@example.com has an account on cortex.example.com, a link to choose a new '
          'password is on its way. Open it on this device.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('the display name edits in place, keeping it on a refusal', (tester) async {
      final fake = FakeBackend(paired: true)..serverUrl = 'https://cortex.example.com';
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      final account = find.ancestor(
        of: find.text('Account'),
        matching: find.byType(SettingsSection),
      );
      await _scrollTo(tester, find.descendant(of: account, matching: find.text('Edit')));
      await _tapShown(tester, find.descendant(of: account, matching: find.text('Edit')));

      final field = find.descendant(of: account, matching: find.byType(TextField));
      expect(tester.widget<TextField>(field).maxLength, 64);
      await tester.enterText(field, 'Refused');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(find.text('Use up to 64 characters, on one line.'), findsOneWidget);
      expect(field, findsOneWidget);

      // Esc puts the name back as it was, sending nothing.
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.descendant(of: account, matching: find.text('Ada')), findsOneWidget);
      expect(fake.renames, ['Refused']);

      await _tapShown(tester, find.descendant(of: account, matching: find.text('Edit')));
      await tester.enterText(field, '  Ada Lovelace ');
      await _tapShown(tester, find.descendant(of: account, matching: find.text('Save')));
      expect(fake.renames.last, 'Ada Lovelace');
      expect(field, findsNothing);
      expect(find.descendant(of: account, matching: find.text('Ada Lovelace')), findsOneWidget);
    });

    testWidgets('Devices lists the account’s devices and offers Add a device', (tester) async {
      await pumpShell(
        tester,
        backend: FakeBackend(paired: true)..serverUrl = 'https://cortex.example.com',
      );
      await _openSettings(tester);
      await _scrollTo(tester, find.text('Laptop (this device)'));
      expect(find.text('Phone'), findsOneWidget);
      expect(find.text('Add a device…'), findsOneWidget);
    });

    testWidgets('an invite shows its link once, and removing a person needs their name', (
      tester,
    ) async {
      final fake = FakeBackend(paired: true)..serverUrl = 'https://cortex.example.com';
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      await _scrollTo(tester, find.text('Invite'));

      final people = find.ancestor(of: find.text('Invite'), matching: find.byType(SettingsSection));
      final fields = find.descendant(of: people, matching: find.byType(TextField));
      await tester.enterText(fields.at(0), 'Linus');
      await tester.enterText(fields.at(1), 'linus@example.com');
      await _tapShown(tester, find.text('Invite'));
      expect(find.text('Send Linus this link. It works once.'), findsOneWidget);
      expect(find.text(_invite), findsOneWidget);
      await _tapShown(tester, find.text('Done'));
      expect(find.text(_invite), findsNothing);

      await _tapShown(tester, find.text('More…').last);
      await _tapShown(tester, find.text('Remove…').last);
      expect(find.text('Remove Alan Turing?'), findsOneWidget);
      await _tapShown(tester, find.text('Remove').last);
      expect(fake.people.removed, isEmpty);

      await tester.enterText(
        find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField)),
        'Alan Turing',
      );
      await tester.pump();
      await _tapShown(tester, find.text('Remove').last);
      expect(fake.people.removed, ['alan']);
    });
  });

  group('Share with', () {
    testWidgets('is named so, and its Remove, which Undo takes back, isn’t red', (tester) async {
      await pumpShell(tester);
      await _openSettings(tester);
      final remove = find.widgetWithText(LabelButton, 'Remove person');
      await _scrollTo(tester, remove);
      final section = find.ancestor(of: remove, matching: find.byType(SettingsSection));
      expect(tester.widget<SettingsSection>(section).title, 'Share with');
      expect(tester.widget<LabelButton>(remove).tone, ButtonTone.quiet);
    });

    testWidgets('adds, edits and removes a peer', (tester) async {
      final fake = FakeBackend();
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      await _scrollTo(tester, find.text('Add a person'));
      expect(find.text('Kept on this device, as no server is set up.'), findsOneWidget);
      expect(find.text('grace@example.com, GitHub grace-h'), findsOneWidget);

      await tester.enterText(_field('Name'), 'Linus');
      await tester.enterText(_field('Email'), 'linus@example.com');
      await _tapShown(tester, find.text('Add a person'));
      expect(fake.people.peerList.last.name, 'Linus');
      expect(find.text('linus@example.com'), findsOneWidget);

      await _tapShown(tester, find.text('Edit…').first);
      final panel = find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField));
      await tester.enterText(panel.at(2), '');
      await _tapShown(tester, find.text('Save'));
      expect(fake.people.peerList.first.githubLogin, isNull);

      await _tapShown(tester, find.text('Remove person').first);
      expect(find.text('Remove Grace Hopper from the people you share with?'), findsNothing);
      expect(fake.people.peerList.map((peer) => peer.name), ['Linus']);
      expect(find.text('Removed Grace Hopper from the people you share with.'), findsOneWidget);

      // Undo adds them back with the same details.
      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(fake.people.peerList.map((peer) => peer.name), ['Linus', 'Grace Hopper']);
      expect(fake.people.peerList.last.email, 'grace@example.com');
      expect(fake.people.peerList.last.githubLogin, isNull);
      expect(find.text('Grace Hopper'), findsOneWidget);
    });

    testWidgets('Undo after leaving Settings puts the person back without a false failure', (
      tester,
    ) async {
      final fake = FakeBackend();
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      await _scrollTo(tester, find.text('Add a person'));
      await _tapShown(tester, find.text('Remove person').first);
      expect(fake.people.peerList.map((peer) => peer.name), isEmpty);

      await tester.tap(find.text('Calendar'));
      await tester.pumpAndSettle();
      expect(find.byType(SettingsView), findsNothing);
      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();

      expect(fake.people.peerList.map((peer) => peer.name), ['Grace Hopper']);
      expect(find.textContaining('Couldn’t put'), findsNothing);
    });

    testWidgets('the GitHub username shows only while a GitHub token is set', (tester) async {
      final fake = FakeBackend();
      fake.github.token = 'none';
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      await _scrollTo(tester, find.text('Add a person'));
      expect(find.text('GitHub username (optional)'), findsNothing);
      expect(find.textContaining('GitHub grace-h'), findsNothing);
      expect(find.textContaining('assign an issue'), findsNothing);
      expect(tester.widget<TextField>(_field('Email')).keyboardType, TextInputType.emailAddress);
    });
  });

  group('Settings → Advanced', () {
    testWidgets('starts folded, and opens on GitHub', (tester) async {
      await pumpShell(tester);
      await _openSettings(tester);
      await _scrollTo(tester, find.text('Advanced'));
      expect(find.text('Save token'), findsNothing);
      expect(find.text('Agent tokens'), findsNothing);

      await _openAdvanced(tester);
      expect(
        find.descendant(of: find.byType(AdvancedSettings), matching: find.text('GitHub')),
        findsOneWidget,
      );
      expect(find.byType(IssuesView), findsNothing);
    });

    testWidgets('the heading is a heading screen readers hear as folded, then open', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await pumpShell(tester);
      await _openSettings(tester);
      await _scrollTo(tester, find.text('Advanced'));

      final heading = find.bySemanticsLabel(RegExp('^Advanced'));
      // The title is not read a second time as its own node.
      expect(heading, findsOneWidget);
      expect(
        tester.getSemantics(heading),
        isSemantics(isHeader: true, isButton: true, hasExpandedState: true, isExpanded: false),
      );

      await _openAdvanced(tester);
      expect(
        tester.getSemantics(find.bySemanticsLabel(RegExp('^Advanced'))),
        isSemantics(isHeader: true, isButton: true, hasExpandedState: true, isExpanded: true),
      );
      semantics.dispose();
    });

    testWidgets('when the server can’t be read, Agent tokens says so and Try again reads it', (
      tester,
    ) async {
      final fake = FakeBackend(paired: true)..serverUrl = 'https://cortex.example.com';
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      fake.serverStateFails = true;
      await _openAdvanced(tester);
      await _scrollTo(tester, find.text('Agent tokens'));
      expect(
        find.textContaining('Couldn’t check whether this device is signed in to a server.'),
        findsOneWidget,
      );

      fake.serverStateFails = false;
      await _tapShown(tester, find.text('Try again'));
      expect(find.textContaining('Couldn’t check whether'), findsNothing);
      expect(find.text('Agent tokens'), findsOneWidget);
      expect(find.textContaining('Tokens let AI agents'), findsOneWidget);
    });

    testWidgets('when the server settings can’t be read, Try again reads them', (tester) async {
      final fake = FakeBackend()..serverUrl = 'https://cortex.example.com';
      await pumpShell(tester, backend: fake);
      fake.serverStateFails = true;
      await _openSettings(tester);
      expect(find.textContaining('Couldn’t read the server settings.'), findsOneWidget);
      expect(_field('Server address'), findsNothing);

      fake.serverStateFails = false;
      await _tapShown(tester, find.text('Try again'));
      expect(find.textContaining('Couldn’t read the server settings.'), findsNothing);
      expect(
        tester.widget<TextField>(_field('Server address')).controller!.text,
        'https://cortex.example.com',
      );
    });

    testWidgets('without a linked repository, Issues stays out of the palette', (tester) async {
      final fake = FakeBackend();
      fake.github.repos = [];
      await pumpShell(tester, backend: fake);
      final workspace = shellWorkspace(tester);
      final ids = [for (final command in workspace.palette.commands()) command.id];
      expect(ids.where((id) => id.startsWith('issues')), isEmpty);
      expect(ids, contains('tasks'));
    });

    testWidgets('the GitHub token goes in a masked field that empties once saved', (tester) async {
      final fake = FakeBackend();
      fake.github.token = 'none';
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      await _openAdvanced(tester);
      await _scrollTo(tester, find.text('Save token'));

      final token = _field('Token');
      expect(tester.widget<TextField>(token).obscureText, isTrue);
      await tester.enterText(token, 'github_pat_test');
      await tester.tap(find.text('Save token'));
      await tester.pumpAndSettle();

      expect(fake.github.token, 'saved');
      expect(find.text('Saved on this device'), findsOneWidget);
      expect(find.text('github_pat_test'), findsNothing);
    });

    testWidgets('Make a token on GitHub opens GitHub’s new-token page with the access filled in', (
      tester,
    ) async {
      final fake = FakeBackend();
      fake.github.token = 'none';
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      await _openAdvanced(tester);
      await _scrollTo(tester, find.text('Make a token on GitHub'));
      expect(find.textContaining('read and write access to Issues, Pull requests'), findsOneWidget);

      await tester.tap(find.text('Make a token on GitHub'));
      await tester.pumpAndSettle();

      final opened = Uri.parse(fake.openedLinks.single);
      expect(opened.origin, 'https://github.com');
      expect(opened.path, '/settings/personal-access-tokens/new');
      expect(opened.queryParameters, {
        'name': 'CortexMD',
        'description': 'Issues, pull requests and branches from CortexMD',
        'issues': 'write',
        'pull_requests': 'write',
        'contents': 'write',
        'actions': 'write',
      });
    });

    testWidgets('lets agents write to a linked repository', (tester) async {
      final fake = FakeBackend()..github.repos = ['octo/notes', 'octo/site'];
      await pumpShell(tester, backend: fake);
      await _openSettings(tester);
      await _openAdvanced(tester);
      await _scrollTo(tester, find.text('octo/site'));

      // The Agents can write switch on octo/site's card.
      final card = find.ancestor(
        of: find.text('Agents can write'),
        matching: find.byKey(const ValueKey('octo/site')),
      );
      final row = find.ancestor(
        of: find.descendant(of: card, matching: find.text('Agents can write')),
        matching: find.byType(Row),
      );
      await tester.tap(find.descendant(of: row.first, matching: find.byType(AppSwitch)));
      await tester.pumpAndSettle();
      expect(fake.github.agentRepos, ['octo/site']);
      expect(fake.github.repos, ['octo/notes', 'octo/site']);
    });
  });

  testWidgets('Import from Notion shows its progress, then opens the page', (tester) async {
    final fake = FakeBackend()..importGate = Completer<void>();
    await pumpShell(tester, backend: fake);
    final workspace = shellWorkspace(tester);
    workspace.pickZip = () async => '/exports/notion.zip';

    unawaited(workspace.importFromNotion());
    await tester.pump();
    workspace.notionProgress.value = (120, 340);
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.text('Importing from Notion… 120 of 340 pages'), findsOneWidget);
    expect(find.byType(ImportProgressCard), findsOneWidget);

    fake.importGate!.complete();
    await tester.pumpAndSettle();
    expect(fake.imported, ['/exports/notion.zip']);
    expect(find.byType(ImportProgressCard), findsNothing);
    expect(find.text('Body of Notion import.'), findsOneWidget);
  });

  testWidgets('a shared page shows its mark, redrawing only that row', (tester) async {
    final fake = FakeBackend();
    await pumpShell(tester, backend: fake);
    expect(
      find
          .byType(Icon)
          .evaluate()
          .where((each) => (each.widget as Icon).icon == AppIcons.publicLink),
      isEmpty,
    );

    fake.marks = [const SharedMark(path: 'Journal.md', people: 0, links: 1)];
    await shellWorkspace(tester).refreshTrees();
    await tester.pumpAndSettle();
    expect(find.byTooltip('Shared by link'), findsOneWidget);

    // A mark that changes alone redraws only its own icon.
    final counts = BuildCounts()..start();
    const shared = SharedMark(path: 'Journal.md', people: 2, links: 0);
    fake.marks = [shared];
    shellWorkspace(tester).sharedMarks.value = {'Journal.md': shared};
    await tester.pump();
    counts.stop();
    expect(find.byTooltip('Shared with 2 people'), findsOneWidget);
    expect(counts.of(SharedMarkIcon), 1);
    expect(counts.of(TreeRowTile), 0);
    expect(counts.of(RowBody), 0);
    expect(counts.of(Sidebar), 0);
  });
}
