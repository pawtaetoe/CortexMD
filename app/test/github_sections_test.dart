// A section's Pull requests, Branches and CI runs (space-repos plan, Phase C): the list and its
// state filter, the repository chip, a pull request's page and its queued comment, branches read
// live and their offline state, and runs with and without an admin key.
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/github_live.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/github/branches_view.dart';
import 'package:cortexmd/src/ui/github/issue_parts.dart';
import 'package:cortexmd/src/ui/github/pull_conversation.dart';
import 'package:cortexmd/src/ui/github/pull_detail.dart';
import 'package:cortexmd/src/ui/github/pull_parts.dart';
import 'package:cortexmd/src/ui/github/pulls_view.dart';
import 'package:cortexmd/src/ui/github/runs_view.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/kit/skeleton.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/fake_github.dart';
import 'support/shell_harness.dart';

const _week = 'Week view keeps all-day events';
const _offline = BridgeError(code: 'SERVER_OFFLINE', message: 'GitHub can’t be reached.');

Future<FakeBackend> _openPulls(
  WidgetTester tester, {
  FakeBackend? backend,
  Size size = const Size(1440, 900),
}) async {
  final fake = await pumpShell(tester, backend: backend, size: size);
  shellWorkspace(tester).openPulls(localSection);
  await tester.pumpAndSettle();
  return fake;
}

Future<FakeBackend> _openBranches(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = await pumpShell(tester, backend: backend);
  shellWorkspace(tester).openCode(localSection, CodeItem.branches);
  await tester.pumpAndSettle();
  return fake;
}

Future<FakeBackend> _openRuns(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = await pumpShell(tester, backend: backend);
  shellWorkspace(tester).openRuns(localSection);
  await tester.pumpAndSettle();
  return fake;
}

// Text inside one view, apart from the sidebar's rows of the same name.
Finder _in(Type view, String text) =>
    find.descendant(of: find.byType(view), matching: find.text(text));

Finder _inPane(String text) =>
    find.descendant(of: find.byType(PullDetailPane), matching: find.text(text));

// The repositories and state the latest pull request read was for.
void _expectRead(FakeBackend fake, List<String> repos, String state) {
  expect(fake.github.pullReads.last.$1, repos);
  expect(fake.github.pullReads.last.$2, state);
}

FakeBackend _twoRepos() {
  final fake = FakeBackend()..github.repos = ['octo/notes', 'octo/api'];
  fake.github.pullList = [
    ...fake.github.pullList,
    pullOf(5, 'Rate limit the API', repo: 'octo/api', head: 'feature/limit'),
  ];
  return fake;
}

void main() {
  group('Pull requests', () {
    testWidgets('list the open ones with draft, review and checks said in words', (tester) async {
      final fake = await _openPulls(tester);
      _expectRead(fake, ['octo/notes'], 'open');
      expect(_in(PullsView, _week), findsOneWidget);
      expect(_in(PullsView, 'Share dialog copies once'), findsOneWidget);
      expect(_in(PullsView, 'Draft: import resume'), findsOneWidget);
      // The merged and closed ones wait behind their filters.
      expect(_in(PullsView, 'Peers show GitHub logins'), findsNothing);
      expect(_in(PullsView, 'Approved'), findsOneWidget);
      expect(_in(PullsView, 'Review needed'), findsOneWidget);
      expect(_in(PullsView, 'Checks failed'), findsOneWidget);
      expect(_in(PullsView, 'Checks running'), findsOneWidget);
      expect(_in(PullsView, 'Draft'), findsOneWidget);
    });

    testWidgets('filter by closed and merged, and one repository needs no chip', (tester) async {
      final fake = await _openPulls(tester);
      await tester.tap(_in(PullsView, 'Merged'));
      await tester.pumpAndSettle();
      _expectRead(fake, ['octo/notes'], 'merged');
      expect(_in(PullsView, 'Peers show GitHub logins'), findsOneWidget);
      expect(_in(PullsView, _week), findsNothing);

      await tester.tap(_in(PullsView, 'Closed'));
      await tester.pumpAndSettle();
      _expectRead(fake, ['octo/notes'], 'closed');
      expect(_in(PullsView, 'Try a new board layout'), findsOneWidget);
      expect(
        find.descendant(of: find.byType(PullRow), matching: find.text('octo/notes')),
        findsNothing,
      );
    });

    testWidgets('say so when a state has none', (tester) async {
      final fake = FakeBackend()..github.pullList = [];
      await _openPulls(tester, backend: fake);
      expect(_in(PullsView, 'No open pull requests in octo/notes.'), findsOneWidget);
    });

    testWidgets('name each row’s repository, and a filter narrows to one', (tester) async {
      final fake = await _openPulls(tester, backend: _twoRepos());
      _expectRead(fake, ['octo/notes', 'octo/api'], 'open');
      final chips = find.descendant(of: find.byType(PullRow), matching: find.text('octo/api'));
      expect(chips, findsOneWidget);
      expect(
        find.descendant(of: find.byType(PullRow), matching: find.text('octo/notes')),
        findsNWidgets(3),
      );

      await tester.tap(_in(PullsView, 'All repositories'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('octo/api').last);
      await tester.pumpAndSettle();
      _expectRead(fake, ['octo/api'], 'open');
      expect(_in(PullsView, 'Rate limit the API'), findsOneWidget);
      expect(_in(PullsView, _week), findsNothing);
    });

    testWidgets('a tokenless device is sent to Settings, not shown an error', (tester) async {
      final fake = FakeBackend()..github.token = 'none';
      await _openPulls(tester, backend: fake);
      expect(
        _in(PullsView, 'Add a GitHub token in Settings → Advanced to bring in pull requests.'),
        findsOneWidget,
      );
      expect(_in(PullsView, 'Open Settings'), findsOneWidget);
    });

    testWidgets('a pull request with a waiting comment is marked in the list', (tester) async {
      final fake = await _openPulls(tester);
      await tester.tap(_in(PullsView, _week));
      await tester.pumpAndSettle();
      await tester.enterText(find.widgetWithText(TextField, 'Write a comment'), 'Ship it');
      await tester.tap(_inPane('Comment').last);
      await tester.pumpAndSettle();
      expect(fake.github.pullComments, [('octo/notes#21', 'Ship it')]);
      expect(find.byType(PendingMark), findsOneWidget);
    });

    testWidgets('selecting one redraws neither the view nor the other rows', (tester) async {
      await _openPulls(tester);
      final counts = BuildCounts()..start();
      await tester.tap(_in(PullsView, _week));
      await tester.pumpAndSettle();
      counts.stop();
      expect(counts.of(PullsView), 0);
      expect(counts.of(PullRow), 0);
    });
  });

  group('A pull request', () {
    Future<FakeBackend> open(WidgetTester tester, {FakeBackend? backend}) async {
      final fake = await _openPulls(tester, backend: backend);
      await tester.tap(_in(PullsView, _week));
      await tester.pumpAndSettle();
      return fake;
    }

    testWidgets('shows its description, checks and comments', (tester) async {
      await open(tester);
      expect(find.textContaining('Keeps all-day events in the week view.'), findsOneWidget);
      expect(_inPane('Every check passed.'), findsOneWidget);
      expect(_inPane('Looks good to me.'), findsOneWidget);
      expect(_inPane('feature/week into main'), findsOneWidget);
    });

    testWidgets('reads with a skeleton first', (tester) async {
      final fake = FakeBackend();
      final hold = fake.github.holdPull = Future<void>.delayed(const Duration(seconds: 1));
      await _openPulls(tester, backend: fake);
      await tester.tap(_in(PullsView, _week));
      await tester.pump(const Duration(milliseconds: 300));
      expect(find.byType(Skeleton), findsOneWidget);
      await tester.pumpAndSettle();
      await hold;
      expect(find.byType(Skeleton), findsNothing);
      expect(find.textContaining('Keeps all-day events in the week view.'), findsOneWidget);
    });

    testWidgets('queues a comment, which shows as waiting to send', (tester) async {
      final fake = await open(tester);
      await tester.enterText(find.widgetWithText(TextField, 'Write a comment'), 'Ship it');
      await tester.tap(_inPane('Comment').last);
      await tester.pumpAndSettle();

      expect(fake.github.pullComments, [('octo/notes#21', 'Ship it')]);
      expect(_inPane('Ship it'), findsOneWidget);
      expect(_inPane('me, waiting to send'), findsOneWidget);
      expect(
        find.text('Comment queued. It reaches GitHub the next time it syncs.'),
        findsOneWidget,
      );
    });

    testWidgets('an empty comment sends nothing', (tester) async {
      final fake = await open(tester);
      await tester.tap(_inPane('Comment').last);
      await tester.pumpAndSettle();
      expect(fake.github.pullComments, isEmpty);
    });

    testWidgets('opens on github.com from the Conversation', (tester) async {
      final fake = await open(tester);
      // The list builds lazily, so the button is scrolled to.
      await tester.scrollUntilVisible(
        _inPane('Open on GitHub'),
        300,
        scrollable: find
            .descendant(of: find.byType(PullConversation), matching: find.byType(Scrollable))
            .first,
      );
      await tester.tap(_inPane('Open on GitHub'));
      await tester.pumpAndSettle();
      expect(fake.openedLinks, ['https://github.com/octo/notes/pull/21']);
    });

    testWidgets('close puts the list back', (tester) async {
      await open(tester);
      await tester.tap(
        find.descendant(of: find.byType(PullDetailPane), matching: find.byIcon(AppIcons.close)),
      );
      await tester.pumpAndSettle();
      expect(find.byType(PullDetailPane), findsNothing);
    });

    testWidgets('takes a phone’s whole screen in the list’s place', (tester) async {
      final fake = await _openPulls(tester, size: const Size(390, 844));
      await tester.tap(_in(PullsView, _week));
      await tester.pumpAndSettle();
      expect(find.byType(PullDetailPane), findsOneWidget);
      expect(find.byType(PullRow), findsNothing);
      expect(fake.github.pullReads, isNotEmpty);
    });
  });

  group('Branches', () {
    testWidgets('show each name, the default and protected marks, and how far from the default', (
      tester,
    ) async {
      final fake = await _openBranches(tester);
      expect(fake.github.branchReads, ['octo/notes']);
      expect(_in(BranchesView, 'main'), findsOneWidget);
      expect(_in(BranchesView, 'Default'), findsOneWidget);
      expect(_in(BranchesView, 'Protected'), findsOneWidget);
      expect(_in(BranchesView, '3 ahead, 1 behind'), findsOneWidget);
      expect(_in(BranchesView, 'stale/old'), findsOneWidget);
      // One with no counts says nothing of them, rather than a zero.
      expect(find.textContaining('0 ahead'), findsNothing);
      expect(find.textContaining('Last commit bbbbbbb,'), findsOneWidget);
    });

    testWidgets('link a branch to its open pull request, which opens in Pull requests', (
      tester,
    ) async {
      final fake = await _openBranches(tester);
      _expectRead(fake, ['octo/notes'], 'open');
      // Only feature/week has an open pull request behind it.
      expect(find.text('Pull request #21'), findsOneWidget);
      await tester.tap(find.text('Pull request #21'));
      await tester.pumpAndSettle();
      expect(find.byType(PullsView), findsOneWidget);
      expect(find.byType(PullDetailPane), findsOneWidget);
    });

    testWidgets('offline says so, and Try again reads them again', (tester) async {
      final fake = FakeBackend()..github.branchFailure = _offline;
      await _openBranches(tester, backend: fake);
      expect(_in(BranchesView, 'Branches need a connection.'), findsOneWidget);
      expect(_in(BranchesView, 'main'), findsNothing);

      fake.github.branchFailure = null;
      await tester.tap(_in(BranchesView, 'Try again'));
      await tester.pumpAndSettle();
      expect(_in(BranchesView, 'Branches need a connection.'), findsNothing);
      expect(_in(BranchesView, 'main'), findsOneWidget);
    });

    testWidgets('read one repository at a time, the first until another is chosen', (tester) async {
      final fake = await _openBranches(tester, backend: _twoRepos());
      expect(fake.github.branchReads, ['octo/notes']);
      await tester.tap(_in(BranchesView, 'octo/notes'));
      await tester.pumpAndSettle();
      expect(find.text('All repositories'), findsNothing);
      await tester.tap(find.text('octo/api').last);
      await tester.pumpAndSettle();
      expect(fake.github.branchReads.last, 'octo/api');
    });

    testWidgets('a repository with no branches says so', (tester) async {
      final fake = FakeBackend()..github.branchList = const <BranchInfo>[];
      await _openBranches(tester, backend: fake);
      expect(_in(BranchesView, 'No branches in octo/notes.'), findsOneWidget);
    });
  });

  group('CI runs', () {
    testWidgets('list the newest first, with workflow, branch, state and how long', (tester) async {
      final fake = await _openRuns(tester);
      expect(fake.github.runReads.last, ['octo/notes']);
      final workflows = [
        for (final row in tester.widgetList<RunRow>(find.byType(RunRow))) row.run.workflow,
      ];
      expect(workflows, ['CI', 'Release', 'CI']);
      expect(_in(RunsView, 'Failed'), findsOneWidget);
      expect(_in(RunsView, 'Running'), findsOneWidget);
      expect(_in(RunsView, 'Succeeded'), findsOneWidget);
      expect(find.textContaining('2 min 5 s'), findsOneWidget);
      expect(find.textContaining('1 h 2 min'), findsOneWidget);
    });

    testWidgets('open a run’s jobs and logs in a tab of their own', (tester) async {
      final fake = await _openRuns(tester);
      await tester.tap(find.byType(RunRow).first);
      await tester.pumpAndSettle();
      expect(
        shellWorkspace(tester).tabs.current.value,
        const RunDetailTarget(localSection, 'Local', 'octo/notes', 301),
      );
      expect(fake.openedLinks, isEmpty);
    });

    testWidgets('offer no re-run or cancel without an admin key', (tester) async {
      final fake = FakeBackend()..repoAdmin.token = 'none';
      await _openRuns(tester, backend: fake);
      expect(find.text('Re-run failed jobs'), findsNothing);
      expect(find.text('Cancel…'), findsNothing);
      expect(_in(RunsView, 'Failed'), findsOneWidget);
    });

    testWidgets('offer re-run on a failed run and cancel on a running one with an admin key', (
      tester,
    ) async {
      final fake = await _openRuns(tester);
      expect(find.text('Re-run failed jobs'), findsOneWidget);
      expect(find.text('Cancel…'), findsOneWidget);

      await tester.tap(find.text('Re-run failed jobs'));
      await tester.pumpAndSettle();
      expect(fake.repoAdmin.calls, contains('rerun 301'));

      await tester.tap(find.text('Cancel…'));
      await tester.pumpAndSettle();
      // It asks first, and nothing stops until it is confirmed.
      expect(fake.repoAdmin.calls, isNot(contains('cancel run 300')));
      await tester.tap(
        find.descendant(of: find.byType(PanelCard), matching: find.text('Cancel run')),
      );
      await tester.pumpAndSettle();
      expect(fake.repoAdmin.calls, contains('cancel run 300'));
    });

    testWidgets('name each run’s repository when there are two or more', (tester) async {
      final fake = _twoRepos();
      fake.github.runList = [
        ...fake.github.runList,
        const RunInfo(
          repo: 'octo/api',
          id: 400,
          workflow: 'Deploy',
          branch: 'main',
          status: 'completed',
          conclusion: 'success',
          createdAt: '2026-12-11T09:00:00Z',
          url: 'https://github.com/octo/api/actions/runs/400',
        ),
      ];
      await _openRuns(tester, backend: fake);
      expect(fake.github.runReads.last, ['octo/notes', 'octo/api']);
      expect(
        find.descendant(of: find.byType(RunRow), matching: find.text('octo/api')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: find.byType(RunRow), matching: find.text('octo/notes')),
        findsNWidgets(3),
      );
    });

    testWidgets('one repository needs no chip', (tester) async {
      await _openRuns(tester);
      expect(
        find.descendant(of: find.byType(RunRow), matching: find.text('octo/notes')),
        findsNothing,
      );
    });

    testWidgets('say so when there are none', (tester) async {
      final fake = FakeBackend()..github.runList = const <RunInfo>[];
      await _openRuns(tester, backend: fake);
      expect(_in(RunsView, 'No CI runs yet in octo/notes.'), findsOneWidget);
    });
  });
}
