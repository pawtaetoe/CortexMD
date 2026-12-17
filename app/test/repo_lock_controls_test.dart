// The read-only lock's own controls: the sidebar's lock beside a GitHub group's heading, and
// Settings → Advanced → GitHub's repository rows with their two switches and Link a
// repository….
import 'package:cortexmd/src/ui/kit/app_switch.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/settings/advanced_settings.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Finder _lock(String section) => find.byKey(ValueKey('github-lock-$section'));

// Settings → Advanced, open and scrolled to `text`.
Future<void> _openAdvanced(WidgetTester tester, String text) async {
  await tester.tap(find.text('Settings'));
  await tester.pumpAndSettle();
  final settings = find
      .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
      .first;
  await tester.scrollUntilVisible(find.text('Advanced'), 300, scrollable: settings);
  await tester.tap(find.text('Advanced'));
  await tester.pumpAndSettle();
  await tester.scrollUntilVisible(find.text(text), 300, scrollable: settings);
  await tester.pumpAndSettle();
}

// The switch in the row labelled `label` of `repo`'s card.
Finder _switchOf(String repo, String label) {
  final card = find.ancestor(of: find.text(label), matching: find.byKey(ValueKey(repo)));
  final row = find.ancestor(
    of: find.descendant(of: card, matching: find.text(label)),
    matching: find.byType(Row),
  );
  return find.descendant(of: row.first, matching: find.byType(AppSwitch));
}

FakeBackend _readOnlyNotes() => FakeBackend()..github.readOnly.add('octo/notes');

void main() {
  group('the sidebar lock', () {
    testWidgets('unlocks a read-only repository, then locks it again', (tester) async {
      final fake = await pumpShell(tester, backend: _readOnlyNotes());
      final workspace = shellWorkspace(tester);
      expect(_lock('local'), findsOneWidget);
      expect(find.byTooltip('octo/notes: read only. Unlock for 30 minutes'), findsOneWidget);
      expect(workspace.repoLocks.editable('octo/notes'), isFalse);

      await tester.tap(_lock('local'));
      await tester.pumpAndSettle();
      expect(fake.github.lockCalls, ['unlock octo/notes']);
      expect(workspace.repoLocks.editable('octo/notes'), isTrue);
      expect(find.byTooltip('octo/notes: editable for 29 min. Lock now'), findsOneWidget);

      await tester.tap(_lock('local'));
      await tester.pumpAndSettle();
      expect(fake.github.lockCalls, ['unlock octo/notes', 'lock octo/notes']);
      expect(workspace.repoLocks.editable('octo/notes'), isFalse);
    });

    testWidgets('shows no lock for a repository the user owns or made always editable', (
      tester,
    ) async {
      final fake = await pumpShell(tester);
      expect(_lock('local'), findsNothing);

      fake.github.readOnly.add('octo/notes');
      await shellWorkspace(tester).repoLocks.read();
      await tester.pumpAndSettle();
      expect(_lock('local'), findsOneWidget);

      await shellWorkspace(tester).repoLocks.setAlwaysEditable('octo/notes', always: true);
      await tester.pumpAndSettle();
      expect(_lock('local'), findsNothing);
    });

    testWidgets('is a row tall on a computer', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.linux;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);
      await pumpShell(tester, backend: _readOnlyNotes());
      final extent = rowExtentOf(tester.element(_lock('local')), touch: false);
      expect(tester.getSize(_lock('local')), Size(extent, extent));
      debugDefaultTargetPlatformOverride = null;
    });

    // A tablet's wide layout keeps a computer's sidebar rows, but the lock still takes a finger.
    testWidgets('a press is at least a finger wide on a touch screen', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.android;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);
      await pumpShell(tester, backend: _readOnlyNotes(), size: const Size(1440, 900));
      expect(tester.getSize(_lock('local')), const Size(48, 48));
      debugDefaultTargetPlatformOverride = null;
    });
  });

  group('Settings → GitHub repositories', () {
    testWidgets('each row says where it is linked and has two labelled switches', (tester) async {
      await pumpShell(tester);
      await _openAdvanced(tester, 'Linked in: This device');
      expect(find.text('octo/notes'), findsWidgets);
      expect(find.text('Always editable'), findsOneWidget);
      expect(find.text('Agents can write'), findsOneWidget);
      // Owned, so it starts editable.
      expect(tester.widget<AppSwitch>(_switchOf('octo/notes', 'Always editable')).value, isTrue);
      expect(find.text('Changes reach GitHub without unlocking.'), findsOneWidget);
    });

    testWidgets('Always editable calls the lock, and Agents can write the allowlist', (
      tester,
    ) async {
      final fake = await pumpShell(tester);
      await _openAdvanced(tester, 'Linked in: This device');

      await tester.tap(_switchOf('octo/notes', 'Always editable'));
      await tester.pumpAndSettle();
      expect(fake.github.lockCalls, ['always octo/notes off']);
      expect(find.text('Read only until you unlock it for 30 minutes.'), findsOneWidget);
      expect(shellWorkspace(tester).repoLocks.editable('octo/notes'), isFalse);

      await tester.tap(_switchOf('octo/notes', 'Always editable'));
      await tester.pumpAndSettle();
      expect(fake.github.lockCalls, ['always octo/notes off', 'always octo/notes on']);
      expect(shellWorkspace(tester).repoLocks.editable('octo/notes'), isTrue);

      await tester.tap(_switchOf('octo/notes', 'Agents can write'));
      await tester.pumpAndSettle();
      expect(fake.github.agentRepos, ['octo/notes']);
      expect(fake.github.lockCalls, hasLength(2));
    });

    testWidgets('Link a repository… asks which section first, then links there', (tester) async {
      final fake = FakeBackend(paired: true)
        ..spaceList.add(
          const SpaceInfo(
            slug: 'team',
            name: 'Team',
            role: 'owner',
            agents: 'read_write',
            archived: false,
            members: 2,
            repos: [],
          ),
        );
      await pumpShell(tester, backend: fake);
      await _openAdvanced(tester, 'Link a repository…');

      await tester.tap(find.text('Link a repository…'));
      await tester.pumpAndSettle();
      expect(find.text('Link to'), findsOneWidget);
      // The menu offers this device beside the sidebar's own section of that name.
      expect(find.text('This device'), findsNWidgets(2));
      await tester.tap(find.text('Team').last);
      await tester.pumpAndSettle();
      expect(find.text('Link repositories to Team'), findsOneWidget);

      await tester.tap(
        find.descendant(of: find.byType(PanelCard), matching: find.text('octo/site')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.descendant(of: find.byType(PanelCard), matching: find.text('Link')));
      await tester.pumpAndSettle();
      expect(fake.github.linkCalls, [('space:team', 'octo/site', true)]);
    });

    testWidgets('with no space to link to, Link a repository… goes straight to this device', (
      tester,
    ) async {
      await pumpShell(tester);
      await _openAdvanced(tester, 'Link a repository…');
      await tester.tap(find.text('Link a repository…'));
      await tester.pumpAndSettle();
      expect(find.text('Link to'), findsNothing);
      expect(find.byType(PanelCard), findsOneWidget);
      expect(find.byType(AdvancedSettings), findsOneWidget);
    });
  });
}
