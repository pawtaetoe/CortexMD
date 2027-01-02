// The sidebar's GitHub group under each section that links repositories, the section menu's
// Link repositories… and Unlink, Issues and Board scoped to a section, the repository filter,
// the Board's project picker and Settings' read-only repository list.
import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/rust/api/github.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/state/issues_state.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/github/issues_view.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/sidebar/foot_row.dart';
import 'package:cortexmd/src/ui/sidebar/github_group.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

SpaceInfo _team({String role = 'owner', List<String> repos = const [], bool archived = false}) =>
    SpaceInfo(
      slug: 'team',
      name: 'Team',
      role: role,
      agents: 'read_write',
      archived: archived,
      members: 2,
      repos: repos,
    );

// Team's links are held by the fake GitHub too, as app-core and the server both hold them.
FakeBackend _withTeam({String role = 'owner', List<String> repos = const []}) {
  final fake = FakeBackend(paired: true)..spaceList.add(_team(role: role, repos: repos));
  if (repos.isNotEmpty) fake.github.spaceRepos['space:team'] = repos;
  return fake;
}

// The group's last row, named as the button in Issues and the view's title are.
const _manage = 'Manage repository';

// The group under one section: Local's, or a space's by slug.
// Zero-height slivers count as offstage, so an empty group is looked for there too.
Finder _group(String section) => find.byKey(ValueKey('github:$section'), skipOffstage: false);

Finder _inGroup(String section, String text) =>
    find.descendant(of: _group(section), matching: find.text(text), skipOffstage: false);

// Scrolls the row into the sidebar's view, then presses it.
Future<void> _tapRow(WidgetTester tester, Finder row) async {
  await tester.ensureVisible(row);
  await tester.pumpAndSettle();
  await tester.tap(row);
  await tester.pumpAndSettle();
}

// A label inside the Issues view, apart from the sidebar's rows of the same name.
Finder _inIssues(String text) =>
    find.descendant(of: find.byType(IssuesView), matching: find.text(text));

// A label inside the open panel, apart from the sidebar behind it.
Finder _inPanel(String text) =>
    find.descendant(of: find.byType(PanelCard), matching: find.text(text));

List<IssuesTarget> _issueTabs(Workspace workspace) => [
  for (final tab in workspace.tabs.tabs.value)
    if (tab.target.value case final IssuesTarget target) target,
];

Future<void> _settle(WidgetTester tester) => tester.pumpAndSettle();

Future<void> _openMenu(WidgetTester tester, String label) async {
  await tester.tap(find.bySemanticsLabel(label));
  await _settle(tester);
}

void main() {
  group('the GitHub group', () {
    testWidgets('shows under a section that links repositories, and not under others', (
      tester,
    ) async {
      final fake = _withTeam(repos: ['octo/team']);
      // Tall enough to build both groups, now that each holds six rows.
      await pumpShell(tester, backend: fake, size: const Size(1440, 1400));
      expect(_inGroup('local', 'GitHub'), findsOneWidget);
      expect(_inGroup('local', 'octo/notes'), findsOneWidget);
      expect(_inGroup('space:team', 'GitHub'), findsOneWidget);
      expect(_inGroup('space:team', 'octo/team'), findsOneWidget);
      for (final row in ['Issues', 'Board', 'Pull requests', 'Code', 'CI runs', _manage]) {
        expect(_inGroup('space:team', row), findsOneWidget, reason: row);
      }
      // Branches moved into Code's strip.
      expect(_inGroup('space:team', 'Branches'), findsNothing);
    });

    testWidgets('keeps its rows in order, with Manage last', (tester) async {
      await pumpShell(tester);
      final tops = [
        for (final row in ['Issues', 'Board', 'Pull requests', 'Code', 'CI runs', _manage])
          tester.getTopLeft(_inGroup('local', row)).dy,
      ];
      expect(tops, [...tops]..sort());
    });

    testDesktop('Pull requests, Code and CI runs open tabs scoped to their section', (
      tester,
    ) async {
      await pumpShell(tester, backend: _withTeam(repos: ['octo/team']));
      final workspace = shellWorkspace(tester);

      await _tapRow(tester, _inGroup('space:team', 'Pull requests'));
      expect(workspace.tabs.current.value, const PullsTarget('space:team', 'Team'));
      expect(tabTitle(workspace.tabs.current.value), 'Pull requests: Team');
      await _tapRow(tester, _inGroup('local', 'Code'));
      expect(workspace.tabs.current.value, const CodeTarget());
      expect(tabTitle(workspace.tabs.current.value), 'Code');
      await _tapRow(tester, _inGroup('space:team', 'CI runs'));
      expect(workspace.tabs.current.value, const RunsTarget('space:team', 'Team'));

      // Each press again shows the section’s own tab rather than making another.
      final count = workspace.tabs.tabs.value.length;
      await _tapRow(tester, _inGroup('space:team', 'Pull requests'));
      await _tapRow(tester, _inGroup('local', 'Code'));
      expect(workspace.tabs.tabs.value, hasLength(count));
      expect(_marked(tester, 'Code'), isTrue);
      expect(_marked(tester, 'CI runs'), isFalse);
    });

    testWidgets('is absent where nothing is linked, so the sidebar looks as before', (
      tester,
    ) async {
      final fake = _withTeam();
      fake.github.repos = [];
      await pumpShell(tester, backend: fake);
      expect(find.text('GitHub'), findsNothing);
      expect(find.text('Issues'), findsNothing);
      expect(find.text('Board'), findsNothing);
    });

    testWidgets('lists several repositories on its heading, in link order', (tester) async {
      final fake = FakeBackend()..github.repos = ['octo/notes', 'octo/api'];
      await pumpShell(tester, backend: fake);
      expect(_inGroup('local', 'octo/notes, octo/api'), findsOneWidget);
    });

    testDesktop('each row opens a tab scoped to its section, so two can be open', (tester) async {
      await pumpShell(tester, backend: _withTeam(repos: ['octo/team']));
      final workspace = shellWorkspace(tester);

      await _tapRow(tester, _inGroup('space:team', 'Issues'));
      await _settle(tester);
      await _tapRow(tester, _inGroup('local', 'Issues'));
      await _settle(tester);

      expect([for (final target in _issueTabs(workspace)) target.section], ['space:team', 'local']);
      expect(find.byType(IssuesView), findsOneWidget);
      expect(tabTitle(workspace.tabs.current.value), 'Issues');
      expect(tabTitle(_issueTabs(workspace).first), 'Issues: Team');

      // Pressing a section's row again shows its own tab rather than making a third.
      await _tapRow(tester, _inGroup('space:team', 'Issues'));
      await _settle(tester);
      expect(_issueTabs(workspace), hasLength(2));
      expect((workspace.tabs.current.value as IssuesTarget).section, 'space:team');
    });

    testWidgets('Issues reads only its own section’s repositories', (tester) async {
      final fake = _withTeam(repos: ['octo/team']);
      await pumpShell(tester, backend: fake);

      await _tapRow(tester, _inGroup('space:team', 'Issues'));
      await _settle(tester);
      expect(fake.github.reads.last, ['octo/team']);

      await _tapRow(tester, _inGroup('local', 'Issues'));
      await _settle(tester);
      expect(fake.github.reads.last, ['octo/notes']);
    });

    testWidgets('Board opens the section’s Board, and the rows mark which one shows', (
      tester,
    ) async {
      await pumpShell(tester);
      final workspace = shellWorkspace(tester);

      await _tapRow(tester, _inGroup('local', 'Board'));
      await _settle(tester);
      expect(workspace.issuesOf('local').mode.value, IssuesMode.board);
      expect(find.text('In progress  2'), findsOneWidget);
      expect(_marked(tester, 'Board'), isTrue);
      expect(_marked(tester, 'Issues'), isFalse);

      await _tapRow(tester, _inGroup('local', 'Issues'));
      await _settle(tester);
      expect(workspace.issuesOf('local').mode.value, IssuesMode.list);
      expect(_marked(tester, 'Issues'), isTrue);
      expect(_marked(tester, 'Board'), isFalse);
      // The Board's own switch moves the mark too, with no new tab.
      await tester.tap(find.descendant(of: find.byType(IssuesView), matching: find.text('Board')));
      await _settle(tester);
      expect(_marked(tester, 'Board'), isTrue);
      expect(_issueTabs(workspace), hasLength(1));
    });

    testWidgets('Manage opens the admin view for the repository', (tester) async {
      await pumpShell(tester);
      await _tapRow(tester, _inGroup('local', _manage));
      await _settle(tester);
      expect(shellWorkspace(tester).tabs.current.value, const AdminTarget('octo/notes'));
    });

    testWidgets('Manage is hidden without an admin key', (tester) async {
      final fake = FakeBackend()..repoAdmin.token = 'none';
      await pumpShell(tester, backend: fake);
      expect(_inGroup('local', _manage), findsNothing);
      expect(_inGroup('local', 'Issues'), findsOneWidget);
    });

    testWidgets('Manage asks which repository when there are several', (tester) async {
      final fake = FakeBackend()..github.repos = ['octo/notes', 'octo/api'];
      await pumpShell(tester, backend: fake);
      await _tapRow(tester, _inGroup('local', _manage));
      await _settle(tester);
      expect(find.text('octo/api'), findsOneWidget);
      await tester.tap(find.text('octo/api'));
      await _settle(tester);
      expect(shellWorkspace(tester).tabs.current.value, const AdminTarget('octo/api'));
    });

    testWidgets('folds with a tap, remembers it, and the notes are untouched', (tester) async {
      final device = MemoryDeviceStore();
      final fake = FakeBackend(device: device);
      await pumpShell(tester, backend: fake);
      expect(_inGroup('local', 'Issues'), findsOneWidget);

      await _tapRow(tester, _inGroup('local', 'GitHub'));
      await _settle(tester);
      expect(_inGroup('local', 'Issues'), findsNothing);
      expect(_inGroup('local', 'octo/notes'), findsOneWidget);
      expect(find.text('Journal'), findsOneWidget);

      // A fresh sidebar over the same device store starts folded.
      await tester.pumpWidget(const SizedBox());
      await pumpShell(tester, backend: FakeBackend(device: device));
      expect(_inGroup('local', 'Issues'), findsNothing);

      await _tapRow(tester, _inGroup('local', 'GitHub'));
      await _settle(tester);
      expect(_inGroup('local', 'Issues'), findsOneWidget);
    });

    testWidgets('never joins the note tree, and folding the section takes it away', (tester) async {
      await pumpShell(tester, backend: _withTeam(repos: ['octo/team']));
      expect(
        find.descendant(of: find.byType(TreeRowTile), matching: find.text('Issues')),
        findsNothing,
      );
      await tester.tap(find.bySemanticsLabel('Fold Team'));
      await _settle(tester);
      expect(_group('space:team'), findsOneWidget);
      expect(_inGroup('space:team', 'Issues'), findsNothing);
    });

    testWidgets('a tokenless device sees one line, and no rows', (tester) async {
      final fake = _withTeam(repos: ['octo/team']);
      fake.github.token = 'none';
      await pumpShell(tester, backend: fake, size: const Size(1440, 1200));
      for (final section in ['local', 'space:team']) {
        expect(_inGroup(section, tokenlessLine), findsOneWidget, reason: section);
        expect(_inGroup(section, 'Issues'), findsNothing);
        expect(_inGroup(section, 'Board'), findsNothing);
        expect(_inGroup(section, _manage), findsNothing);
      }
    });

    testWidgets('a links change redraws the group alone, never the notes', (tester) async {
      final fake = _withTeam(repos: ['octo/team']);
      await pumpShell(tester, backend: fake);
      final workspace = shellWorkspace(tester);

      final counts = BuildCounts()..start();
      await workspace.links.link('space:team', ['octo/site']);
      await _settle(tester);
      counts.stop();

      expect(_inGroup('space:team', 'octo/team, octo/site'), findsOneWidget);
      expect(counts.of(TreeRowTile), 0);
      expect(counts.of(SideSection), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(TabFace), 0);
    });

    testWidgets('a tab switch redraws only the group row whose mark moved', (tester) async {
      await pumpShell(tester);
      await _tapRow(tester, _inGroup('local', 'Issues'));
      await _settle(tester);

      final counts = BuildCounts()..start();
      await tester.tap(find.text('Journal'));
      await _settle(tester);
      counts.stop();

      expect(_marked(tester, 'Issues'), isFalse);
      // The Issues row loses its mark; no other row of the group moves.
      expect(counts.of(FootRow), lessThanOrEqualTo(2));
      expect(counts.of(GitHubGroup), 0);
      expect(counts.of(SideSection), 0);
      expect(counts.of(Sidebar), 0);
    });

    testWidgets('the spaces list firing again with the same links redraws nothing', (tester) async {
      await pumpShell(tester, backend: _withTeam(repos: ['octo/team']));
      final workspace = shellWorkspace(tester);

      final counts = BuildCounts()..start();
      await workspace.refreshTrees();
      await _settle(tester);
      counts.stop();

      expect(counts.of(GitHubGroup), 0);
    });
  });

  group('linking from a section’s menu', () {
    testWidgets('Local links a repository picked from the token’s list', (tester) async {
      final fake = FakeBackend();
      await pumpShell(tester, backend: fake);
      await _openMenu(tester, 'This device menu');
      expect(find.text('Unlink octo/notes'), findsOneWidget);
      await tester.tap(find.text('Link repositories…'));
      await _settle(tester);

      // What Local already links isn't offered again.
      expect(_inPanel('octo/notes'), findsNothing);
      await tester.tap(_inPanel('octo/site'));
      await tester.pump();
      await tester.tap(find.text('Link'));
      await _settle(tester);

      expect(fake.github.repos, ['octo/notes', 'octo/site']);
      expect(_inGroup('local', 'octo/notes, octo/site'), findsOneWidget);
      expect(find.text('Linked octo/site to This device.'), findsOneWidget);
    });

    testWidgets('a typed owner/name links when the list can’t say', (tester) async {
      final fake = FakeBackend();
      await pumpShell(tester, backend: fake);
      await _openMenu(tester, 'This device menu');
      await tester.tap(find.text('Link repositories…'));
      await _settle(tester);
      await tester.enterText(find.byType(TextField).last, 'octo/typed');
      await tester.tap(find.text('Link'));
      await _settle(tester);
      expect(fake.github.repos, ['octo/notes', 'octo/typed']);
    });

    testWidgets('linking with nothing picked or typed says so and stays open', (tester) async {
      final fake = FakeBackend();
      await pumpShell(tester, backend: fake);
      await _openMenu(tester, 'This device menu');
      await tester.tap(find.text('Link repositories…'));
      await _settle(tester);
      await tester.tap(find.text('Link'));
      await _settle(tester);
      expect(find.text('Pick a repository, or type its name as owner/repository.'), findsOneWidget);
      expect(fake.github.repos, ['octo/notes']);
    });

    testWidgets('Unlink drops one repository, and the last takes the group away', (tester) async {
      final fake = FakeBackend();
      await pumpShell(tester, backend: fake);
      await _openMenu(tester, 'This device menu');
      await tester.tap(find.text('Unlink octo/notes'));
      await _settle(tester);

      expect(fake.github.repos, isEmpty);
      expect(find.text('GitHub'), findsNothing);
      expect(find.text('Unlinked octo/notes from This device.'), findsOneWidget);
    });

    testWidgets('a space’s owner links and unlinks for every member', (tester) async {
      final fake = _withTeam();
      await pumpShell(tester, backend: fake);
      expect(_group('space:team'), findsOneWidget);
      expect(_inGroup('space:team', 'GitHub'), findsNothing);

      await _openMenu(tester, 'Team menu');
      await tester.tap(find.text('Link repositories…'));
      await _settle(tester);
      await tester.tap(find.text('octo/site'));
      await tester.pump();
      await tester.tap(find.text('Link'));
      await _settle(tester);

      expect(fake.github.spaceRepos['space:team'], ['octo/site']);
      expect(_inGroup('space:team', 'octo/site'), findsOneWidget);

      await _openMenu(tester, 'Team menu');
      await tester.tap(find.text('Unlink octo/site'));
      await _settle(tester);
      expect(fake.github.spaceRepos['space:team'], isEmpty);
      expect(_inGroup('space:team', 'GitHub'), findsNothing);
    });

    testWidgets('a member who isn’t the owner can’t link or unlink', (tester) async {
      await pumpShell(
        tester,
        backend: _withTeam(role: 'editor', repos: ['octo/team']),
      );
      await _openMenu(tester, 'Team menu');
      expect(find.text('Only its owner can change this space.'), findsOneWidget);
      expect(find.text('Link repositories…'), findsNothing);
      expect(find.text('Unlink octo/team'), findsNothing);
    });

    testWidgets('an archived space offers no links to change', (tester) async {
      final fake = FakeBackend(paired: true)..spaceList.add(_team(archived: true));
      await pumpShell(tester, backend: fake);
      await _openMenu(tester, 'Team menu');
      expect(find.text('Link repositories…'), findsNothing);
    });

    testWidgets('a refusal from the server is said in words, with the panel kept open', (
      tester,
    ) async {
      final fake = _withTeam();
      await pumpShell(tester, backend: fake);
      await _openMenu(tester, 'Team menu');
      await tester.tap(find.text('Link repositories…'));
      await _settle(tester);
      fake.github.linkFailure = 'A space can link at most 50 repositories.';
      await tester.enterText(find.byType(TextField).last, 'octo/one-more');
      await tester.tap(find.text('Link'));
      await _settle(tester);

      expect(find.text('A space can link at most 50 repositories.'), findsOneWidget);
      expect(find.text('Link'), findsOneWidget);
      expect(fake.github.spaceRepos['space:team'], isNull);
    });

    testWidgets('the palette has one Open Issues command for each linked section', (tester) async {
      await pumpShell(tester, backend: _withTeam(repos: ['octo/team']));
      final workspace = shellWorkspace(tester);
      final titles = [for (final command in workspace.palette.commands()) command.label];
      expect(titles, containsAll(['Open Issues: This device', 'Open Issues: Team']));
      expect(titles, isNot(contains('Open Issues')));

      final team = workspace.palette.commands().firstWhere(
        (command) => command.label == 'Open Issues: Team',
      );
      await team.run();
      await _settle(tester);
      expect((workspace.tabs.current.value as IssuesTarget).section, 'space:team');
    });

    testWidgets('and one command each for Pull requests, Code and CI runs', (tester) async {
      await pumpShell(tester, backend: _withTeam(repos: ['octo/team']));
      final workspace = shellWorkspace(tester);
      final titles = [for (final command in workspace.palette.commands()) command.label];
      expect(
        titles,
        containsAll([
          'Open Pull requests: This device',
          'Open Pull requests: Team',
          'Open Code: This device',
          'Open Code: Team',
          'Open CI runs: This device',
          'Open CI runs: Team',
        ]),
      );
      final runs = workspace.palette.commands().firstWhere(
        (command) => command.label == 'Open CI runs: Team',
      );
      await runs.run();
      await _settle(tester);
      expect(workspace.tabs.current.value, const RunsTarget('space:team', 'Team'));
    });

    testWidgets('a section with no links has no Open Issues command', (tester) async {
      final fake = _withTeam();
      fake.github.repos = [];
      await pumpShell(tester, backend: fake);
      final titles = [
        for (final command in shellWorkspace(tester).palette.commands()) command.label,
      ];
      for (final view in ['Issues', 'Pull requests', 'Code', 'CI runs']) {
        expect(titles.where((title) => title.startsWith('Open $view')), isEmpty, reason: view);
      }
    });
  });

  group('saved tabs', () {
    test('Issues saved before sections had links restores as Local’s', () {
      final tabs = TabsState()
        ..restore({
          'active': 1,
          'tabs': [
            {'view': 'new'},
            {'view': 'issues'},
          ],
        }, (_) => true);
      final target = tabs.current.value as IssuesTarget;
      expect(target.section, 'local');
      expect(tabs.tabs.value, hasLength(2));
    });

    test('a section’s Issues saves with its section and comes back', () {
      final tabs = TabsState()..openView(const IssuesTarget('space:team', 'Team'));
      final saved = tabs.snapshot();
      expect((saved['tabs']! as List).last, {
        'view': 'issues',
        'section': 'space:team',
        'name': 'Team',
      });

      final restored = TabsState()..restore(saved, (_) => true);
      expect(restored.current.value, const IssuesTarget('space:team'));
    });

    test('Pull requests, Code and CI runs save with their section and come back', () {
      final tabs = TabsState()
        ..openView(const PullsTarget('space:team', 'Team'))
        ..openView(const CodeTarget('local', 'Local', CodeItem.commits))
        ..openView(const RunsTarget('space:team', 'Team'));
      final saved = tabs.snapshot();
      expect(
        [for (final tab in (saved['tabs']! as List).skip(1)) (tab as Map)['view']],
        ['pulls', 'code', 'runs'],
      );

      final restored = TabsState()..restore(saved, (_) => true);
      final targets = [for (final tab in restored.tabs.value) tab.target.value];
      expect(targets, [
        isA<TabTarget>(),
        const PullsTarget('space:team'),
        const CodeTarget(),
        const RunsTarget('space:team'),
      ]);
      expect((targets[2] as CodeTarget).item, CodeItem.commits);
    });

    test('a Branches tab saved before Code held it comes back as Code with Branches chosen', () {
      final tabs = TabsState()
        ..restore({
          'active': 1,
          'tabs': [
            {'view': 'new'},
            {'view': 'branches', 'section': 'space:team', 'name': 'Team'},
          ],
        }, (_) => true);
      final target = tabs.current.value as CodeTarget;
      expect(target.section, 'space:team');
      expect(target.name, 'Team');
      expect(target.item, CodeItem.branches);
    });

    test('one section’s Issues and Pull requests are different tabs', () {
      final tabs = TabsState()
        ..openView(const IssuesTarget('local'))
        ..openView(const PullsTarget('local'))
        ..openView(const IssuesTarget('local'));
      expect(tabs.tabs.value.where((tab) => tab.target.value is SectionTarget), hasLength(2));
    });

    test('openView keeps one tab per section', () {
      final tabs = TabsState()
        ..openView(const IssuesTarget('local'))
        ..openView(const IssuesTarget('space:team', 'Team'))
        ..openView(const IssuesTarget('local'));
      expect(tabs.tabs.value.where((tab) => tab.target.value is IssuesTarget), hasLength(2));
    });
  });

  group('the repository filter and the Board’s project', () {
    testWidgets('a section with two repositories gets a filter that passes one', (tester) async {
      final fake = FakeBackend()..github.repos = ['octo/notes', 'octo/api'];
      await pumpShell(tester, backend: fake);
      await _tapRow(tester, _inGroup('local', 'Issues'));
      await _settle(tester);
      expect(fake.github.reads.last, ['octo/notes', 'octo/api']);

      // The chip names the filter; its menu lists every repository and All.
      await tester.tap(_inIssues('All repositories'));
      await _settle(tester);
      await tester.tap(find.text('octo/api'));
      await _settle(tester);
      expect(fake.github.reads.last, ['octo/api']);

      await tester.tap(_inIssues('octo/api'));
      await _settle(tester);
      await tester.tap(find.text('All repositories'));
      await _settle(tester);
      expect(fake.github.reads.last, ['octo/notes', 'octo/api']);
    });

    testWidgets('one repository needs no filter, only its name', (tester) async {
      await pumpShell(tester);
      await _tapRow(tester, _inGroup('local', 'Issues'));
      await _settle(tester);
      expect(_inIssues('All repositories'), findsNothing);
      expect(_inIssues('octo/notes'), findsOneWidget);
      await tester.tap(_inIssues('octo/notes'));
      await _settle(tester);
      expect(find.text('All repositories'), findsNothing);
    });

    testWidgets('the Board lists the section’s projects and defaults to the first', (tester) async {
      final fake = FakeBackend();
      fake.github.extraProjects.add(
        const IssueProject(
          id: 'P2',
          title: 'Backlog',
          canUpdate: true,
          statusOptions: ['Open', 'Done'],
        ),
      );
      await pumpShell(tester, backend: fake);
      await _tapRow(tester, _inGroup('local', 'Board'));
      await _settle(tester);
      expect(fake.github.boardProjects.last, 'P1');

      await tester.tap(_inIssues('Roadmap'));
      await _settle(tester);
      await tester.tap(find.text('Backlog'));
      await _settle(tester);
      expect(fake.github.boardProjects.last, 'P2');
      expect(_inIssues('Backlog'), findsOneWidget);
    });

    testWidgets('a single project needs no picker', (tester) async {
      await pumpShell(tester);
      await _tapRow(tester, _inGroup('local', 'Board'));
      await _settle(tester);
      expect(_inIssues('Roadmap'), findsNothing);
    });

    testWidgets('the project is remembered per section and kept on the device', (tester) async {
      final device = MemoryDeviceStore();
      final fake = FakeBackend(paired: true, device: device)
        ..spaceList.add(_team(repos: ['octo/team']));
      fake.github.extraProjects.add(
        const IssueProject(id: 'P2', title: 'Backlog', canUpdate: true, statusOptions: ['Open']),
      );
      await pumpShell(tester, backend: fake);
      final workspace = shellWorkspace(tester);

      await _tapRow(tester, _inGroup('space:team', 'Board'));
      await _settle(tester);
      await tester.tap(_inIssues('Roadmap'));
      await _settle(tester);
      await tester.tap(find.text('Backlog'));
      await _settle(tester);
      expect(workspace.issuesOf('space:team').project.value, 'P2');
      expect(device.read('issues-project:space:team'), 'P2');

      // Local's choice is its own: still the first project.
      await _tapRow(tester, _inGroup('local', 'Board'));
      await _settle(tester);
      expect(workspace.issuesOf('local').activeProject?.id, 'P1');
    });

    testWidgets('New issue asks which repository when there are several', (tester) async {
      final fake = FakeBackend()..github.repos = ['octo/notes', 'octo/api'];
      await pumpShell(tester, backend: fake);
      await _tapRow(tester, _inGroup('local', 'Issues'));
      await _settle(tester);
      await tester.tap(_inIssues('New issue'));
      await _settle(tester);
      final panel = find.byType(PanelCard);
      await tester.tap(_inPanel('octo/notes'));
      await _settle(tester);
      await tester.tap(find.text('octo/api').last);
      await _settle(tester);
      expect(_inPanel('octo/api'), findsOneWidget);
      await tester.enterText(
        find.descendant(of: panel, matching: find.byType(TextField)).first,
        'Crash on start',
      );
      await tester.tap(find.text('Create issue'));
      await _settle(tester);
      expect(fake.github.created.single.$1, 'octo/api');
    });
  });

  group('Settings → Advanced → GitHub', () {
    testWidgets('lists each repository with the sections that link it, read-only', (tester) async {
      final fake = _withTeam(repos: ['octo/notes', 'octo/team']);
      await pumpShell(tester, backend: fake);
      shellWorkspace(tester).openSettings();
      await _settle(tester);
      await tester.scrollUntilVisible(
        find.text('Advanced'),
        300,
        scrollable: find
            .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
            .first,
      );
      await tester.tap(find.text('Advanced'));
      await _settle(tester);
      await tester.scrollUntilVisible(
        find.text('Admin token'),
        300,
        scrollable: find
            .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
            .first,
      );

      expect(find.text('Linked in: This device, Team'), findsOneWidget);
      expect(find.text('Add a repository'), findsNothing);
      expect(find.text('Add'), findsNothing);
      expect(find.text('Pick…'), findsNothing);
      expect(find.text('Remove'), findsNothing);
      // The agent switch stays.
      expect(find.text('Agents can write'), findsWidgets);
    });
  });
}

// Whether a group row of Local's is marked as the place being shown.
bool _marked(WidgetTester tester, String label) => tester
    .widget<Pressable>(
      find.ancestor(of: _inGroup('local', label), matching: find.byType(Pressable)).first,
    )
    .selected;
