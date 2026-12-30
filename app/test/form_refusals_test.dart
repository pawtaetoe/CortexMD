// Forms keep what was typed when a save is refused, say why beside it, and use the right words:
// GitHub's tokens, the people to share with, a page's own properties, New event and the
// read-only note of GitHub's forms.
import 'dart:async';

import 'package:cortexmd/src/folder/property_types.dart';
import 'package:cortexmd/src/state/property_schema.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/calendar/new_event_dialog.dart';
import 'package:cortexmd/src/ui/github/branch_actions.dart';
import 'package:cortexmd/src/ui/github/issues_view.dart';
import 'package:cortexmd/src/ui/github/lock_scope.dart';
import 'package:cortexmd/src/ui/github/new_issue_dialog.dart';
import 'package:cortexmd/src/ui/github/new_pull_dialog.dart';
import 'package:cortexmd/src/ui/kit/app_switch.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/notice_layer.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/layout.dart';
import 'package:cortexmd/src/ui/settings/github_settings.dart';
import 'package:cortexmd/src/ui/settings/peers_settings.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/views/simple_views.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/bare_host.dart';
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/sweep.dart';

const _repo = 'octo/notes';
const _full = 'The disk is full. Free some space, then try again.';
const _offline = 'The server can’t be reached.';

Finder _field(String label) => find.descendant(
  of: find.ancestor(of: find.text(label), matching: find.byType(SettingsField)),
  matching: find.byType(TextField),
);

String _textIn(WidgetTester tester, String label) =>
    tester.widget<TextField>(_field(label)).controller!.text;

Finder _inPanel(Finder finder) => find.descendant(of: find.byType(PanelCard), matching: finder);

Finder _toast(String words) =>
    find.descendant(of: find.byType(NoticeLayer), matching: find.textContaining(words));

Future<void> _tap(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pumpAndSettle();
  await tester.tap(target);
  await tester.pumpAndSettle();
}

Finder get _settingsList =>
    find.descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable)).first;

Future<void> _openGitHub(WidgetTester tester) async {
  shellWorkspace(tester).tabs.open(const SettingsTarget());
  await tester.pumpAndSettle();
  await tester.scrollUntilVisible(find.text('Advanced'), 300, scrollable: _settingsList);
  await _tap(tester, find.text('Advanced'));
  await tester.scrollUntilVisible(
    find.byType(GitHubSettingsSection),
    300,
    scrollable: _settingsList,
  );
  await tester.pumpAndSettle();
}

Future<void> _openPeople(WidgetTester tester) async {
  shellWorkspace(tester).tabs.open(const SettingsTarget());
  await tester.pumpAndSettle();
  await tester.scrollUntilVisible(find.text('Add a person'), 300, scrollable: _settingsList);
  await tester.pumpAndSettle();
}

// Sweeps one section of Settings alone, in the room that Settings gives it beside the sidebar.
Future<void> _sweepSection(
  WidgetTester tester, {
  required FakeBackend Function() backend,
  required Widget Function(Workspace workspace) section,
  required Future<void> Function(String at) check,
  Future<void> Function()? act,
}) => sweep(
  tester,
  leastDesktop: 640,
  open: () async {
    tester.view
      ..physicalSize = const Size(1440, 900)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final workspace = Workspace(backend());
    await workspace.start();
    await tester.pumpWidget(
      BareHost(
        workspace: workspace,
        child: LayoutBuilder(
          builder: (context, constraints) => Padding(
            padding: EdgeInsets.only(
              left: isPhone(context) ? 0 : sidebarWidth(context, constraints.maxWidth),
            ),
            child: ViewColumn(children: [section(workspace)]),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await act?.call();
  },
  check: check,
);

// Expects `words` once, below `above` and over `below`.
void _expectBetween(WidgetTester tester, String words, {required Finder above, Finder? below}) {
  expect(find.text(words), findsOneWidget);
  final line = tester.getRect(find.text(words));
  expect(line.top, greaterThanOrEqualTo(tester.getRect(above).bottom));
  if (below != null) expect(line.bottom, lessThanOrEqualTo(tester.getRect(below).top));
}

// Projects' sub-page Native app, and Stage, a select Projects defines.
FakeBackend _projects() => FakeBackend()
  ..properties['Projects/Native app.md'] = {'Stage': 'Build'}
  ..propertyDefs['Projects.md'] = [
    definition('Stage', PropertyType.select, ['Idea', 'Build']),
  ];

Future<void> _openNativeApp(WidgetTester tester) async {
  await shellWorkspace(tester).openPage('Projects/Native app.md', 'Native app');
  await tester.pumpAndSettle();
}

Future<void> _newProperty(WidgetTester tester) async {
  await _tap(tester, find.bySemanticsLabel(RegExp('^Add a property')));
  await _tap(tester, find.text('New property…'));
}

Future<void> _editStage(WidgetTester tester) async {
  await _tap(tester, find.bySemanticsLabel('Property Stage'));
  await _tap(tester, find.text('Edit property…'));
}

void main() {
  setUpAll(loadAppFonts);

  group('GitHub tokens', () {
    // What the fake refuses, as app-core refuses text that is no token.
    const refusal =
        'That doesn’t look like a GitHub token. Paste a token that starts with ghp_ or '
        'github_pat_.';

    testWidgets('a refused token keeps both fields, and says why under its own', (tester) async {
      final fake = FakeBackend();
      fake.github.token = 'none';
      fake.repoAdmin.token = 'none';
      await pumpShell(tester, backend: fake);
      await _openGitHub(tester);
      await tester.enterText(_field('Token'), 'wrong');
      await tester.enterText(_field('Admin token'), 'github_pat_admin');
      await _tap(tester, find.text('Save token'));

      expect(_textIn(tester, 'Token'), 'wrong');
      expect(_textIn(tester, 'Admin token'), 'github_pat_admin');
      _expectBetween(tester, refusal, above: _field('Token'), below: find.text('Repositories'));

      // Typing answers it.
      await tester.enterText(_field('Token'), 'github_pat_test');
      await tester.pump();
      expect(find.text(refusal), findsNothing);
    });

    testWidgets('a refused admin token keeps both fields, and says why under its own', (
      tester,
    ) async {
      final fake = FakeBackend();
      fake.github.token = 'none';
      fake.repoAdmin
        ..token = 'none'
        ..tokenFailure = _offline;
      await pumpShell(tester, backend: fake);
      await _openGitHub(tester);
      await tester.enterText(_field('Token'), 'github_pat_test');
      await tester.enterText(_field('Admin token'), 'github_pat_admin');
      await _tap(tester, find.text('Save admin token'));

      expect(_textIn(tester, 'Token'), 'github_pat_test');
      expect(_textIn(tester, 'Admin token'), 'github_pat_admin');
      _expectBetween(tester, _offline, above: _field('Admin token'));
    });

    testWidgets('a saved token empties its own field only', (tester) async {
      final fake = FakeBackend();
      fake.github.token = 'none';
      fake.repoAdmin.token = 'none';
      await pumpShell(tester, backend: fake);
      await _openGitHub(tester);
      await tester.enterText(_field('Token'), 'github_pat_test');
      await tester.enterText(_field('Admin token'), 'github_pat_admin');
      await _tap(tester, find.text('Save token'));
      expect(_toast('GitHub token saved. Bringing in issues.'), findsOneWidget);
      expect(_textIn(tester, 'Replace the token'), isEmpty);
      expect(_textIn(tester, 'Admin token'), 'github_pat_admin');

      await _tap(tester, find.text('Save admin token'));
      expect(_toast('Admin token saved.'), findsOneWidget);
      expect(_textIn(tester, 'Replace the admin token'), isEmpty);
    });

    for (final (field, button, below) in [
      ('Token', 'Save token', 'Repositories'),
      ('Admin token', 'Save admin token', null),
    ]) {
      testWidgets('$button on an empty field asks for a token under it', (tester) async {
        final fake = FakeBackend();
        fake.github.token = 'none';
        fake.repoAdmin.token = 'none';
        await pumpShell(tester, backend: fake);
        await _openGitHub(tester);
        await tester.enterText(_field(field), '  ');
        await _tap(tester, find.text(button));
        _expectBetween(
          tester,
          'Paste a token first.',
          above: _field(field),
          below: below == null ? null : find.text(below),
        );
        expect(fake.github.token, 'none');
        expect(fake.repoAdmin.token, 'none');
      });
    }

    testWidgets('with no repository linked, saving says to link one next', (tester) async {
      final fake = FakeBackend();
      fake.github
        ..token = 'none'
        ..repos = [];
      await pumpShell(tester, backend: fake);
      await _openGitHub(tester);
      await tester.enterText(_field('Token'), 'github_pat_test');
      await _tap(tester, find.text('Save token'));
      expect(_toast('GitHub token saved. Link a repository next.'), findsOneWidget);
    });

    testWidgets('are called tokens everywhere, never keys', (tester) async {
      final fake = FakeBackend();
      await pumpShell(tester, backend: fake);
      await _openGitHub(tester);
      final keys = find.descendant(
        of: find.byType(GitHubSettingsSection),
        matching: find.textContaining(RegExp(r'\bkeys?\b', caseSensitive: false)),
      );
      expect(keys, findsNothing);
      expect(find.text('Replace the token'), findsOneWidget);
      expect(find.text('Replace the admin token'), findsOneWidget);

      await _tap(tester, find.text('Remove…').last);
      expect(find.text('Remove the admin token?'), findsOneWidget);
      expect(
        find.text('Manage repository closes until an admin token is added again.'),
        findsOneWidget,
      );
      await _tap(tester, _inPanel(find.text('Remove token')));
      expect(_toast('Admin token removed.'), findsOneWidget);
      expect(keys, findsNothing);
      expect(fake.repoAdmin.token, 'none');
    });

    testWidgets('Manage repository asks for an admin token too', (tester) async {
      final fake = FakeBackend();
      fake.repoAdmin.token = 'none';
      await pumpShell(tester, backend: fake);
      shellWorkspace(tester).openAdmin(_repo);
      await tester.pumpAndSettle();
      expect(
        find.text('Add an admin token in Settings → Advanced to manage repositories.'),
        findsOneWidget,
      );
    });

    testWidgets('a repository’s switch that is refused says so with the repositories', (
      tester,
    ) async {
      final fake = FakeBackend();
      fake.github
        ..readOnly.add(_repo)
        ..lockFailure = _offline;
      await pumpShell(tester, backend: fake);
      await _openGitHub(tester);
      final card = find.byKey(const ValueKey(_repo));
      await _tap(tester, find.descendant(of: card, matching: find.byType(AppSwitch)).first);
      _expectBetween(
        tester,
        'Couldn’t change $_repo. $_offline',
        above: card,
        below: _field('Replace the admin token'),
      );
    });

    testWidgets('fit any width and text size, reasons and all', (tester) async {
      await _sweepSection(
        tester,
        backend: () {
          final fake = FakeBackend();
          fake.github.token = 'none';
          fake.repoAdmin.token = 'none';
          return fake;
        },
        section: (workspace) => GitHubSettingsSection(workspace: workspace),
        act: () async {
          await tester.enterText(_field('Token'), 'wrong');
          await _tap(tester, find.text('Save token'));
          await _tap(tester, find.text('Save admin token'));
        },
        check: (at) async {
          final section = tester.getRect(find.byType(GitHubSettingsSection));
          for (final words in [refusal, 'Paste a token first.', 'Save token', 'Save admin token']) {
            final shown = tester.getRect(find.text(words));
            expect(shown.left, greaterThanOrEqualTo(section.left), reason: '$words $at');
            // A flexed line can end a rounding error past the edge.
            expect(shown.right, lessThanOrEqualTo(section.right + 0.01), reason: '$words $at');
          }
          for (final label in ['Token', 'Admin token']) {
            expect(tester.getSize(_field(label)).width, greaterThan(100), reason: '$label $at');
          }
        },
      );
    });
  });

  group('Edit person', () {
    Future<FakeBackend> openGrace(WidgetTester tester) async {
      final fake = await pumpShell(tester);
      await _openPeople(tester);
      await _tap(tester, find.text('Edit…').first);
      return fake;
    }

    testWidgets('refused, stays with what was typed and says why above Save', (tester) async {
      final fake = await openGrace(tester);
      fake.people.editFailure = _offline;
      await tester.enterText(_inPanel(find.byType(TextField)).at(0), 'Grace B. Hopper');
      await tester.enterText(_inPanel(find.byType(TextField)).at(1), 'grace@navy.example');
      await tester.enterText(_inPanel(find.byType(TextField)).at(2), 'ghopper');
      await _tap(tester, _inPanel(find.text('Save')));

      expect(
        [
          for (final field in tester.widgetList<TextField>(_inPanel(find.byType(TextField))))
            field.controller!.text,
        ],
        ['Grace B. Hopper', 'grace@navy.example', 'ghopper'],
      );
      _expectBetween(
        tester,
        'Couldn’t save Grace Hopper. $_offline',
        above: _inPanel(find.byType(TextField)).at(2),
        below: _inPanel(find.text('Save')),
      );
      expect(_toast('Couldn’t save'), findsNothing);

      // The same words save once the server answers.
      fake.people.editFailure = null;
      await _tap(tester, _inPanel(find.text('Save')));
      expect(find.byType(PanelCard), findsNothing);
      expect(_toast('Saved Grace B. Hopper.'), findsOneWidget);
      expect(find.text('grace@navy.example, GitHub ghopper'), findsOneWidget);
    });

    for (final (name, email) in [('', 'grace@example.com'), ('Grace', 'grace.example.com')]) {
      testWidgets('takes “$name” with “$email” no more than Add a person does', (tester) async {
        final fake = await openGrace(tester);
        await tester.enterText(_inPanel(find.byType(TextField)).at(0), name);
        await tester.enterText(_inPanel(find.byType(TextField)).at(1), email);
        await _tap(tester, _inPanel(find.text('Save')));
        expect(_inPanel(find.text('Give their name and email address.')), findsOneWidget);
        expect(fake.people.peerList.single.name, 'Grace Hopper');
        expect(fake.people.peerList.single.email, 'grace@example.com');
      });
    }

    testWidgets('closed while it saves, still says how that ended', (tester) async {
      final fake = await openGrace(tester);
      final held = Completer<void>();
      fake.people
        ..editFailure = _offline
        ..editHeld = held.future;
      await tester.tap(_inPanel(find.text('Save')));
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byType(PanelCard), findsNothing);
      held.complete();
      await tester.pumpAndSettle();
      expect(_toast('Couldn’t save Grace Hopper. $_offline'), findsOneWidget);
    });

    testWidgets('saved as it closes, takes nothing else down with it', (tester) async {
      final fake = await openGrace(tester);
      final held = Completer<void>();
      fake.people.editHeld = held.future;
      await tester.tap(_inPanel(find.text('Save')));
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 20));
      expect(find.byType(PanelCard), findsOneWidget, reason: 'still closing');
      held.complete();
      await tester.pumpAndSettle();
      expect(find.byType(PanelCard), findsNothing);
      expect(find.byType(SettingsView), findsOneWidget);
      expect(_toast('Saved Grace Hopper.'), findsOneWidget);
    });
  });

  testWidgets('Add a person fits any width and text size, a phone’s fields across it', (
    tester,
  ) async {
    await _sweepSection(
      tester,
      backend: FakeBackend.new,
      section: (workspace) => PeersSection(workspace: workspace),
      check: (at) async {
        final section = tester.getRect(find.byType(PeersSection));
        final phone = isPhone(tester.element(find.byType(PeersSection)));
        for (final label in ['Name', 'Email', 'GitHub username (optional)']) {
          final field = tester.getRect(_field(label));
          expect(field.left, greaterThanOrEqualTo(section.left), reason: '$label $at');
          expect(field.right, lessThanOrEqualTo(section.right), reason: '$label $at');
          if (phone) expect(field.width, section.width, reason: '$label $at');
        }
        expect(
          tester.getRect(find.widgetWithText(LabelButton, 'Add a person')).right,
          lessThanOrEqualTo(section.right),
          reason: at,
        );
      },
    );
  });

  group('A page’s own property', () {
    testWidgets('refused as new, the panel stays with its name and choices', (tester) async {
      final fake = await pumpShell(tester, backend: _projects());
      await _openNativeApp(tester);
      await _newProperty(tester);
      await tester.enterText(_field('Name'), 'Owner');
      await _tap(tester, find.bySemanticsLabel(RegExp('^Type: ')));
      await _tap(tester, find.text(PropertyType.select.label).last);
      for (final (at, choice) in ['Ada', 'Grace'].indexed) {
        await _tap(tester, find.text('Add a choice'));
        await tester.enterText(_field('Choice ${at + 1}'), choice);
      }
      fake.definePropertyFailure = _full;
      await _tap(tester, find.text('Add property'));

      expect(_textIn(tester, 'Name'), 'Owner');
      expect(_textIn(tester, 'Choice 1'), 'Ada');
      expect(_textIn(tester, 'Choice 2'), 'Grace');
      // Once: the page behind doesn't say it as well.
      _expectBetween(
        tester,
        'Couldn’t add Owner. $_full',
        above: find.text('Add a choice'),
        below: find.text('Add property'),
      );
      expect(_toast('Couldn’t add'), findsNothing);

      fake.definePropertyFailure = null;
      await _tap(tester, find.text('Add property'));
      expect(find.text('New property'), findsNothing);
      expect(fake.propertyDefs['Projects.md']!.last.name, 'Owner');
      expect(fake.propertyDefs['Projects.md']!.last.choices, ['Ada', 'Grace']);
    });

    testWidgets('refused a new name, the panel stays with it', (tester) async {
      final fake = await pumpShell(tester, backend: _projects());
      await _openNativeApp(tester);
      await _editStage(tester);
      fake.renamePropertyFailure = _full;
      await tester.enterText(_field('Name'), 'Phase');
      await _tap(tester, find.text('Save'));

      expect(_textIn(tester, 'Name'), 'Phase');
      _expectBetween(
        tester,
        'Couldn’t rename Stage. $_full',
        above: find.text('Add a choice'),
        below: find.text('Save'),
      );
      expect(fake.propertyDefs['Projects.md']!.single.name, 'Stage');

      await _tap(tester, _inPanel(find.text('Cancel')));
      await discardTyped(tester);
      await tester.pumpAndSettle();
      expect(find.byType(PanelCard), findsNothing);
      expect(find.textContaining('Couldn’t rename'), findsNothing);
    });

    testWidgets('renamed but refused its choices, saves only those the next time', (tester) async {
      final fake = await pumpShell(tester, backend: _projects());
      await _openNativeApp(tester);
      await _editStage(tester);
      fake.definePropertyFailure = _full;
      await tester.enterText(_field('Name'), 'Phase');
      await tester.enterText(_field('Choice 2'), 'Building');
      await _tap(tester, find.text('Save'));
      expect(find.text('Couldn’t change Phase. $_full'), findsOneWidget);
      expect(_textIn(tester, 'Choice 2'), 'Building');
      expect(find.text('Edit Phase'), findsOneWidget);

      fake.definePropertyFailure = null;
      await _tap(tester, find.text('Save'));
      expect(find.byType(PanelCard), findsNothing);
      final saved = fake.propertyDefs['Projects.md']!.single;
      expect(saved.name, 'Phase');
      expect(saved.choices, ['Idea', 'Building']);
    });

    testWidgets('refused in the Table’s header, says it in the panel alone', (tester) async {
      final fake = await pumpShell(tester, backend: _projects());
      final workspace = shellWorkspace(tester);
      await workspace.openPage('Projects.md', 'Projects');
      await tester.pumpAndSettle();
      await _tap(tester, find.bySemanticsLabel('Page menu'));
      await _tap(tester, find.bySemanticsLabel('Show as table'));
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      await _tap(tester, find.bySemanticsLabel('Add a property'));
      await tester.enterText(_field('Name'), 'Owner');
      fake.definePropertyFailure = _full;
      await _tap(tester, find.text('Add property'));
      expect(find.text('Couldn’t add Owner. $_full'), findsOneWidget);
      expect(_inPanel(find.text('Couldn’t add Owner. $_full')), findsOneWidget);
      expect(_textIn(tester, 'Name'), 'Owner');
    });

    testWidgets('refused after its panel closed, is said on the page', (tester) async {
      final fake = await pumpShell(tester, backend: _projects());
      await _openNativeApp(tester);
      await _newProperty(tester);
      final held = Completer<void>();
      fake
        ..definePropertyFailure = _full
        ..definePropertyHeld = held.future;
      await tester.enterText(_field('Name'), 'Owner');
      await tester.tap(find.text('Add property'));
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await discardTyped(tester);
      await tester.pump(const Duration(seconds: 1));
      await tester.pump(const Duration(seconds: 1));
      held.complete();
      await tester.pumpAndSettle();
      expect(find.byType(PanelCard), findsNothing);
      expect(find.text('Couldn’t add Owner. $_full'), findsOneWidget);
    });

    test('refused while the file can’t be read either, keeps the ones as written', () async {
      final fake = _projects();
      final schema = PropertySchema(fake, 'Projects.md');
      await schema.load();
      fake
        ..definePropertyFailure = _full
        ..folderViewsFailure = _full;
      expect(await schema.defineProperty(definition('Owner', PropertyType.text)), isFalse);
      expect(schema.definitions.value.map((each) => each.name), ['Stage']);
      expect(schema.takeFailure(), 'Couldn’t add Owner. $_full');
      expect(schema.failure.value, isNull);
      schema.dispose();
    });
  });

  group('Manage repository', () {
    Future<FakeBackend> openArea(WidgetTester tester, String area) async {
      final fake = await pumpShell(tester);
      shellWorkspace(tester).openAdmin(_repo);
      await tester.pumpAndSettle();
      await _tap(tester, find.text(area).first);
      fake.repoAdmin.saveRefusal = _offline;
      return fake;
    }

    testWidgets('a secret refused keeps its name and value, cleared once it is saved', (
      tester,
    ) async {
      final fake = await openArea(tester, 'Secrets');
      await tester.enterText(_field('Name'), 'API_KEY');
      await tester.enterText(_field('Value'), 'hunter2');
      await _tap(tester, find.text('Add secret'));
      expect(_toast(_offline), findsOneWidget);
      expect(_textIn(tester, 'Name'), 'API_KEY');
      expect(_textIn(tester, 'Value'), 'hunter2');

      fake.repoAdmin.saveRefusal = null;
      await _tap(tester, find.text('Add secret'));
      expect(fake.repoAdmin.calls, contains('set secret API_KEY'));
      expect(_textIn(tester, 'Name'), '');
      expect(_textIn(tester, 'Value'), '');
    });

    testWidgets('a secret’s new value refused stays in its panel, with why', (tester) async {
      final fake = await openArea(tester, 'Secrets');
      await tester.enterText(_field('Value'), 'for another');
      await _tap(tester, find.text('Replace…').first);
      await tester.enterText(_field('New value'), 'hunter2');
      await _tap(tester, find.text('Save secret'));
      expect(_inPanel(find.text('Couldn’t save the secret DEPLOY_KEY. $_offline')), findsOneWidget);
      expect(_textIn(tester, 'New value'), 'hunter2');

      fake.repoAdmin.saveRefusal = null;
      await _tap(tester, find.text('Save secret'));
      expect(find.byType(PanelCard), findsNothing);
      expect(fake.repoAdmin.calls, contains('set secret DEPLOY_KEY'));
      expect(_toast('Saved the secret DEPLOY_KEY.'), findsOneWidget);
      // What waited in the row for a new secret is still there.
      expect(_textIn(tester, 'Value'), 'for another');
    });

    testWidgets('a variable refused keeps its name and value', (tester) async {
      await openArea(tester, 'Variables');
      await tester.enterText(_field('Name'), 'NODE_VERSION');
      await tester.enterText(_field('Value'), '24');
      await _tap(tester, find.text('Save variable'));
      expect(_toast(_offline), findsOneWidget);
      expect(_textIn(tester, 'Name'), 'NODE_VERSION');
      expect(_textIn(tester, 'Value'), '24');
    });

    testWidgets('a workflow refused keeps the branch typed, with why', (tester) async {
      final fake = await openArea(tester, 'Actions');
      await _tap(tester, find.text('Run workflow…'));
      await tester.enterText(_field('Branch or tag'), 'release/0.6');
      await _tap(tester, find.text('Run workflow'));
      expect(_inPanel(find.text('Couldn’t start Release. $_offline')), findsOneWidget);
      expect(_textIn(tester, 'Branch or tag'), 'release/0.6');

      fake.repoAdmin.saveRefusal = null;
      await _tap(tester, find.text('Run workflow'));
      expect(find.byType(PanelCard), findsNothing);
      expect(fake.repoAdmin.calls, contains('dispatch 5 on release/0.6'));
    });

    testWidgets('a workflow refused after its panel closed says so on the page', (tester) async {
      final fake = await openArea(tester, 'Actions');
      await _tap(tester, find.text('Run workflow…'));
      final gate = fake.repoAdmin.saveGate = Completer();
      await tester.tap(find.text('Run workflow'));
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump(const Duration(milliseconds: 20));
      gate.complete();
      await tester.pumpAndSettle();
      expect(find.byType(PanelCard), findsNothing);
      expect(find.byType(Shell), findsOneWidget);
      expect(_toast('Couldn’t start Release. $_offline'), findsOneWidget);
    });

    testWidgets('a webhook refused keeps its address and secret', (tester) async {
      final fake = await openArea(tester, 'Webhooks');
      await tester.enterText(_field('Address'), 'https://hooks.example.com/a');
      await tester.enterText(_field('Secret (optional)'), 'hunter2');
      await _tap(tester, find.text('Add webhook'));
      expect(_textIn(tester, 'Address'), 'https://hooks.example.com/a');
      expect(_textIn(tester, 'Secret (optional)'), 'hunter2');

      fake.repoAdmin.saveRefusal = null;
      await _tap(tester, find.text('Add webhook'));
      expect(_textIn(tester, 'Address'), '');
      expect(_textIn(tester, 'Secret (optional)'), '');
    });

    for (final (area, field, button) in [
      ('Secrets', 'Value', 'Add secret'),
      ('Variables', 'Value', 'Save variable'),
      ('Webhooks', 'Address', 'Add webhook'),
    ]) {
      testWidgets('$area saved after the view closed breaks nothing', (tester) async {
        final fake = await openArea(tester, area);
        fake.repoAdmin.saveRefusal = null;
        final gate = fake.repoAdmin.saveGate = Completer();
        if (area != 'Webhooks') await tester.enterText(_field('Name'), 'API_KEY');
        await tester.enterText(_field(field), 'https://hooks.example.com');
        await tester.ensureVisible(find.text(button));
        await tester.pumpAndSettle();
        await tester.tap(find.text(button));
        await tester.pump();
        final tabs = shellWorkspace(tester).tabs;
        tabs.close(tabs.activeId.value);
        await tester.pumpAndSettle();
        gate.complete();
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
      });
    }
  });

  group('A save that ends as its panel closes', () {
    for (final (name, open, field, button) in [
      (
        'New issue',
        (BuildContext context, Workspace workspace) =>
            showNewIssue(context, workspace, workspace.issuesOf(localSection)),
        'Title',
        'Create issue',
      ),
      (
        'New pull request',
        (BuildContext context, Workspace workspace) => showNewPull(
          context,
          workspace,
          section: localSection,
          repos: const [_repo],
          repo: _repo,
          head: 'feature/import',
        ),
        'Title',
        'Create pull request',
      ),
      (
        'New branch',
        (BuildContext context, Workspace workspace) => showNewBranch(
          context,
          workspace,
          repo: _repo,
          branches: const ['main'],
          start: 'main',
          onMade: () {},
        ),
        'Name',
        'Create branch',
      ),
    ]) {
      testWidgets('$name leaves the page under it', (tester) async {
        final fake = await pumpShell(tester);
        final workspace = shellWorkspace(tester);
        await workspace.issuesOf(localSection).open();
        unawaited(open(tester.element(find.byType(Shell)), workspace));
        await tester.pumpAndSettle();
        await tester.enterText(_field(field), 'something');
        final gate = fake.github.createGate = Completer();
        await tester.ensureVisible(_inPanel(find.text(button)));
        await tester.pumpAndSettle();
        await tester.tap(_inPanel(find.text(button)));
        await tester.pump();
        // Discard starts the fade; the save ends before it is over.
        final panel = tester.element(find.byType(PanelCard));
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await discardTyped(tester);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 20));
        expect(panel.mounted, isTrue);
        expect(panelOpen(panel), isFalse);
        gate.complete();
        await tester.pumpAndSettle();
        expect(find.byType(PanelCard), findsNothing);
        expect(find.byType(Shell), findsOneWidget);
      });
    }
  });

  group('Enter in a field', () {
    bool focused(WidgetTester tester, String label) =>
        tester.widget<TextField>(_field(label)).focusNode?.hasPrimaryFocus ??
        tester
            .state<EditableTextState>(
              find.descendant(of: _field(label), matching: find.byType(EditableText)),
            )
            .widget
            .focusNode
            .hasPrimaryFocus;

    Future<FakeBackend> openReplace(WidgetTester tester) async {
      final fake = await pumpShell(tester);
      shellWorkspace(tester).openAdmin(_repo);
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Replace…').first);
      await tester.enterText(_field('New value'), 'hunter2');
      return fake;
    }

    testWidgets('has the focus back when the save is refused, and not before', (tester) async {
      final fake = await openReplace(tester);
      final gate = fake.repoAdmin.saveGate = Completer();
      fake.repoAdmin.saveRefusal = _offline;
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pump();
      await tester.pump();
      expect(focused(tester, 'New value'), isFalse);
      gate.complete();
      await tester.pumpAndSettle();
      expect(focused(tester, 'New value'), isTrue);
      expect(_textIn(tester, 'New value'), 'hunter2');
    });

    testWidgets('has it back when the form finds something wrong at once', (tester) async {
      await pumpShell(tester);
      final workspace = shellWorkspace(tester);
      await workspace.issuesOf(localSection).open();
      unawaited(
        showNewIssue(
          tester.element(find.byType(Shell)),
          workspace,
          workspace.issuesOf(localSection),
        ),
      );
      await tester.pumpAndSettle();
      await tester.showKeyboard(_field('Title'));
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(find.text('Give the issue a title.'), findsOneWidget);
      expect(focused(tester, 'Title'), isTrue);
    });

    testWidgets('leaves the focus where the user put it meanwhile', (tester) async {
      final fake = await pumpShell(tester);
      shellWorkspace(tester).tabs.open(const SettingsTarget());
      await _openGitHub(tester);
      fake.repoAdmin.tokenFailure = _offline;
      await tester.enterText(_field('Replace the admin token'), 'github_pat_admin');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.showKeyboard(_field('Replace the token'));
      await tester.pumpAndSettle();
      expect(focused(tester, 'Replace the token'), isTrue);
    });

    testWidgets('has no focus in a field its save emptied', (tester) async {
      final fake = FakeBackend();
      fake.github.token = 'none';
      await pumpShell(tester, backend: fake);
      await _openGitHub(tester);
      await tester.enterText(_field('Token'), 'github_pat_test');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(_textIn(tester, 'Replace the token'), '');
      expect(focused(tester, 'Replace the token'), isFalse);
    });
  });

  group('New event', () {
    Future<void> open(WidgetTester tester) async {
      await pumpShell(tester);
      final workspace = shellWorkspace(tester);
      unawaited(
        showNewEvent(
          tester.element(find.byType(Shell)),
          day: '2026-12-08',
          calendar: workspace.calendar,
          workspace: workspace,
        ),
      );
      await tester.pumpAndSettle();
    }

    Future<void> pick(WidgetTester tester, String field, String at) async {
      await _tap(tester, find.bySemanticsLabel(RegExp('^$field: .*Change $field')));
      await tester.enterText(find.byType(TextField).last, at);
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
    }

    testWidgets('names the day picked, not the one it opened on', (tester) async {
      await open(tester);
      expect(find.text('A page dated Tuesday, December 8, 2026.'), findsOneWidget);
      await _tap(tester, find.bySemanticsLabel(RegExp('^Date: .*Change Date')));
      await _tap(tester, find.bySemanticsLabel(RegExp('December 10, 2026')).last);
      expect(find.text('A page dated Thursday, December 10, 2026.'), findsOneWidget);
      expect(find.textContaining('December 8, 2026'), findsNothing);
    });

    testWidgets('a time put right takes its message away', (tester) async {
      await open(tester);
      await tester.enterText(_inPanel(find.byType(TextField)), 'Call');
      await pick(tester, 'Ends', '10:00');
      await _tap(tester, find.text('Make event'));
      expect(find.text('Add a start time before an end time.'), findsOneWidget);
      await pick(tester, 'Time', '11:00');
      expect(find.text('Add a start time before an end time.'), findsNothing);

      await _tap(tester, find.text('Make event'));
      expect(find.text('The end time must be after the start.'), findsOneWidget);
      await _tap(tester, find.bySemanticsLabel('Clear Ends'));
      expect(find.text('The end time must be after the start.'), findsNothing);
    });
  });

  group('A form whose repository locks again', () {
    // New issue, filled in, with the repository's unlock run out since.
    Future<FakeBackend> openLocked(WidgetTester tester) async {
      final fake = FakeBackend()..github.readOnly.add(_repo);
      await pumpShell(tester, backend: fake);
      final workspace = shellWorkspace(tester);
      await workspace.repoLocks.unlock(_repo);
      workspace.openIssues();
      await tester.pumpAndSettle();
      await _tap(
        tester,
        find.descendant(of: find.byType(IssuesView), matching: find.text('New issue')),
      );
      await tester.enterText(_field('Title'), 'Crash on start');
      await tester.enterText(_field('Description'), 'Since the last update.');
      await workspace.repoLocks.lock(_repo);
      await tester.pumpAndSettle();
      return fake;
    }

    bool canCreate(WidgetTester tester) =>
        tester.widget<LabelButton>(find.widgetWithText(LabelButton, 'Create issue')).onPressed !=
        null;

    testWidgets('unlocks from the form, its text kept', (tester) async {
      final fake = await openLocked(tester);
      expect(canCreate(tester), isFalse);
      await _tap(tester, _inPanel(find.text('Unlock for 30 min')));

      expect(fake.github.lockCalls.last, 'unlock $_repo');
      expect(canCreate(tester), isTrue);
      expect(find.text('$_repo is read only. Unlock it to make changes.'), findsNothing);
      expect(_textIn(tester, 'Title'), 'Crash on start');
      expect(_textIn(tester, 'Description'), 'Since the last update.');
      await _tap(tester, find.text('Create issue'));
      expect(fake.github.created.single, (_repo, 'Crash on start', 'Since the last update.'));
      // Leaves no unlock timer behind.
      await shellWorkspace(tester).repoLocks.lock(_repo);
    });

    testWidgets('says why an unlock was refused', (tester) async {
      final fake = await openLocked(tester);
      fake.github.lockFailure = _offline;
      await _tap(tester, _inPanel(find.text('Unlock for 30 min')));
      expect(_inPanel(find.text('Couldn’t unlock $_repo. $_offline')), findsOneWidget);
      expect(canCreate(tester), isFalse);

      fake.github.lockFailure = null;
      await _tap(tester, _inPanel(find.text('Unlock for 30 min')));
      expect(find.textContaining('Couldn’t unlock'), findsNothing);
      expect(canCreate(tester), isTrue);
      await shellWorkspace(tester).repoLocks.lock(_repo);
    });

    testDesktop('keeps the keyboard in the form once unlocked', (tester) async {
      await openLocked(tester);
      final button = Focus.of(tester.element(_inPanel(find.text('Unlock for 30 min'))));
      // Reached from below, so Cancel is where the focus was last.
      Focus.of(tester.element(_inPanel(find.text('Cancel')))).requestFocus();
      await tester.pump();
      button.requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(canCreate(tester), isTrue);
      // On the field before the button that has gone.
      final focused = FocusManager.instance.primaryFocus!.context!;
      expect(focused.findAncestorWidgetOfExactType<SettingsField>()?.label, 'Description');
      // Escape still reaches the form.
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await discardTyped(tester);
      await tester.pumpAndSettle();
      expect(find.byType(PanelCard), findsNothing);
      await shellWorkspace(tester).repoLocks.lock(_repo);
    });

    testWidgets('its note and button fit any width and text size', (tester) async {
      await sweep(
        tester,
        open: () async {
          final workspace = Workspace(FakeBackend()..github.readOnly.add(_repo));
          await workspace.start();
          await workspace.issuesOf(localSection).open();
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.reset);
          await tester.pumpWidget(BareHost(workspace: workspace));
          unawaited(
            showNewIssue(
              tester.element(find.byType(Placeholder)),
              workspace,
              workspace.issuesOf(localSection),
            ),
          );
          await tester.pumpAndSettle();
        },
        check: (at) async {
          final note = tester.getRect(find.byType(ReadOnlyNote));
          for (final words in [
            '$_repo is read only. Unlock it to make changes.',
            'Unlock for 30 min',
          ]) {
            final shown = tester.getRect(_inPanel(find.text(words)));
            expect(shown.left, greaterThanOrEqualTo(note.left), reason: '$words $at');
            expect(shown.right, lessThanOrEqualTo(note.right), reason: '$words $at');
          }
        },
      );
    });
  });
}
