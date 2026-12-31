// Branch and pull request writes that go straight to GitHub (Phase D): New branch, Delete with
// Restore, New pull request and its banner, the pull request's tabs, Edit, Close or Reopen and
// the Merge box. Offline their buttons are off with the reason, while comments still queue; a
// 403 names the permission to add.
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/app_switch.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/github_live.dart';
import 'package:cortexmd/src/rust/api/github_pulls.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/github/section_parts.dart' show RefreshButton;
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/github/branches_view.dart';
import 'package:cortexmd/src/ui/github/diff_comments.dart';
import 'package:cortexmd/src/ui/github/diff_view.dart';
import 'package:cortexmd/src/ui/github/live_parts.dart';
import 'package:cortexmd/src/ui/github/merge_box.dart';
import 'package:cortexmd/src/ui/github/new_pull_dialog.dart';
import 'package:cortexmd/src/ui/github/pull_parts.dart';
import 'package:cortexmd/src/ui/github/pull_conversation.dart';
import 'package:cortexmd/src/ui/github/pull_detail.dart';
import 'package:cortexmd/src/ui/github/pull_files_tab.dart';
import 'package:cortexmd/src/ui/github/pulls_view.dart';
import 'package:cortexmd/src/ui/github/review_bar.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/fake_github.dart';
import 'support/shell_harness.dart';

const _week = 'Week view keeps all-day events';
const _pull = 'octo/notes#21';
const _tall = Size(1440, 1800);

BridgeError _denied(String permission) => BridgeError(
  code: 'POLICY_DENIED',
  message:
      'This token can’t do that. In GitHub → Settings → Developer settings → Fine-grained '
      'tokens, give it $permission: Read and write.',
);

PullLive _live({
  String? blocked,
  List<String> methods = const ['merge', 'squash', 'rebase'],
  bool canDelete = true,
  String sha = 'f00dfeed1234',
}) => PullLive(
  headSha: sha,
  headRepo: 'octo/notes',
  mergeable: blocked == null,
  mergeableState: blocked == null ? 'clean' : 'blocked',
  mergeMethods: methods,
  blocked: blocked,
  canDeleteBranch: canDelete,
  mergeTitle: 'Merge pull request #21 from octo/feature/week',
  mergeMessage: 'Week view keeps all-day events',
  squashTitle: 'Week view keeps all-day events (#21)',
  squashMessage: '* Keep all-day events\n* Fix the week header',
);

Future<FakeBackend> _openBranches(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = await pumpShell(tester, backend: backend);
  shellWorkspace(tester).openCode(localSection, CodeItem.branches);
  await tester.pumpAndSettle();
  return fake;
}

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

Future<FakeBackend> _openPull(
  WidgetTester tester, {
  FakeBackend? backend,
  Size size = _tall,
}) async {
  final fake = await _openPulls(tester, backend: backend, size: size);
  await tester.tap(_in(PullsView, _week));
  await tester.pumpAndSettle();
  return fake;
}

Finder _in(Type view, String text) =>
    find.descendant(of: find.byType(view), matching: find.text(text));

Finder _inPane(String text) =>
    find.descendant(of: find.byType(PullDetailPane), matching: find.text(text));

Finder _inPanel(String text) =>
    find.descendant(of: find.byType(PanelCard), matching: find.text(text));

LabelButton _button(WidgetTester tester, String label) =>
    tester.widget<LabelButton>(find.widgetWithText(LabelButton, label));

// The text boxes of the open dialog.
Finder get _fields => find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField));

// Presses a button or tab of the pull request, scrolling it into view first: the tab strip
// scrolls sideways, and the tests' font is wide.
Future<void> _tapPane(WidgetTester tester, String text) async {
  await tester.ensureVisible(_inPane(text).first);
  await tester.tap(_inPane(text).first);
  await tester.pumpAndSettle();
}

// Words inside a comment's card, and the box in it.
Finder _inCard<T extends Widget>(String text) =>
    find.descendant(of: find.byType(T), matching: find.text(text)).last;

Finder _fieldOf<T extends Widget>() =>
    find.descendant(of: find.byType(T), matching: find.byType(TextField));

// Opens the box on the diff's added line `number` and writes `words` in it.
Future<void> _writeOnLine(WidgetTester tester, String words, {int number = 11}) async {
  final row = find.byWidgetPredicate(
    (widget) => widget is DiffLineRow && widget.line.old == null && widget.line.new_ == number,
  );
  await tester.tap(find.descendant(of: row, matching: find.text('$number')));
  await tester.pumpAndSettle();
  await tester.enterText(_fieldOf<ComposerCard>(), words);
  await tester.pumpAndSettle();
}

// The Refresh at the top, and the event app-core ends a sync with.
Future<void> _refreshAll(WidgetTester tester, FakeBackend fake) async {
  await tester.tap(find.bySemanticsLabel('Refresh'));
  fake.eventSink.add(const AppEvent(name: 'github-changed', payload: ''));
  await tester.pumpAndSettle();
}

const _question = LineComment(
  id: 7,
  path: 'lib/week.dart',
  line: 12,
  side: 'RIGHT',
  author: 'ada',
  body: 'Why seven?',
  createdAt: '2026-12-13T09:00:00Z',
  outdated: false,
);

// A branch pushed `minutes` ago.
BranchInfo _pushed(String name, int minutes) => BranchInfo(
  repo: 'octo/notes',
  name: name,
  sha: 'ddddddd4444',
  committedAt: DateTime.now().toUtc().subtract(Duration(minutes: minutes)).toIso8601String(),
  protected: false,
  isDefault: false,
);

void main() {
  group('Branch actions', () {
    testWidgets('Delete asks first, and Restore brings the branch back at the same sha', (
      tester,
    ) async {
      final fake = await _openBranches(tester);
      await tester.tap(find.bySemanticsLabel('Delete branch stale/old'));
      await tester.pumpAndSettle();
      // Nothing is deleted until it is confirmed.
      expect(fake.github.deletedBranches, isEmpty);
      expect(_inPanel('Delete stale/old?'), findsOneWidget);
      await tester.tap(_inPanel('Delete branch'));
      await tester.pumpAndSettle();
      expect(fake.github.deletedBranches, ['stale/old']);
      expect(_in(BranchesView, 'stale/old'), findsNothing);
      expect(find.text('Deleted stale/old.'), findsOneWidget);

      await tester.tap(find.text('Restore'));
      await tester.pumpAndSettle();
      // The sha it had, not the default's.
      expect(fake.github.createdBranches, [('stale/old', 'ccccccc3333')]);
      expect(_in(BranchesView, 'stale/old'), findsOneWidget);
      expect(find.text('Restored stale/old.'), findsOneWidget);
    });

    testWidgets('cancelling the question deletes nothing', (tester) async {
      final fake = await _openBranches(tester);
      await tester.tap(find.bySemanticsLabel('Delete branch stale/old'));
      await tester.pumpAndSettle();
      await tester.tap(_inPanel('Cancel'));
      await tester.pumpAndSettle();
      expect(fake.github.deletedBranches, isEmpty);
      expect(_in(BranchesView, 'stale/old'), findsOneWidget);
    });

    testWidgets('Restore is on offer for ten seconds', (tester) async {
      await _openBranches(tester);
      await tester.tap(find.bySemanticsLabel('Delete branch stale/old'));
      await tester.pumpAndSettle();
      await tester.tap(_inPanel('Delete branch'));
      await tester.pumpAndSettle();
      await tester.pump(const Duration(seconds: 9));
      expect(find.text('Restore'), findsOneWidget);
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(find.text('Restore'), findsNothing);
    });

    testWidgets('the default and a protected branch have no Delete', (tester) async {
      final fake = FakeBackend();
      fake.github.branchList = [
        ...fake.github.branchList,
        const BranchInfo(
          repo: 'octo/notes',
          name: 'release/1.0',
          sha: 'eeeeeee5555',
          committedAt: '2026-12-01T09:00:00Z',
          protected: true,
          isDefault: false,
        ),
      ];
      await _openBranches(tester, backend: fake);
      // main is the default and protected; release/1.0 is only protected.
      expect(find.bySemanticsLabel('Delete branch main'), findsNothing);
      expect(find.bySemanticsLabel('Delete branch release/1.0'), findsNothing);
      expect(find.bySemanticsLabel('Delete branch feature/week'), findsOneWidget);
      expect(find.bySemanticsLabel('Delete branch stale/old'), findsOneWidget);
    });

    testWidgets('a token without Contents access is told which permission to add', (tester) async {
      final fake = await _openBranches(tester);
      fake.github.writeFailures['deleteBranch'] = _denied('Contents');
      await tester.tap(find.bySemanticsLabel('Delete branch stale/old'));
      await tester.pumpAndSettle();
      await tester.tap(_inPanel('Delete branch'));
      await tester.pumpAndSettle();
      expect(find.textContaining('give it Contents: Read and write.'), findsOneWidget);
      expect(_in(BranchesView, 'stale/old'), findsOneWidget);
    });

    testWidgets('New branch starts from the default branch, or the one chosen', (tester) async {
      final fake = await _openBranches(tester);
      await tester.tap(_in(BranchesView, 'New branch'));
      await tester.pumpAndSettle();
      await tester.enterText(_fields, 'feature/agenda');
      await tester.tap(_inPanel('Create branch'));
      await tester.pumpAndSettle();
      expect(fake.github.createdBranches, [('feature/agenda', 'main')]);
      expect(_in(BranchesView, 'feature/agenda'), findsOneWidget);
    });

    testWidgets('New branch asks for a name', (tester) async {
      final fake = await _openBranches(tester);
      await tester.tap(_in(BranchesView, 'New branch'));
      await tester.pumpAndSettle();
      await tester.tap(_inPanel('Create branch'));
      await tester.pumpAndSettle();
      expect(_inPanel('Give the branch a name.'), findsOneWidget);
      expect(fake.github.createdBranches, isEmpty);
    });

    testWidgets('a refusal while creating shows in the dialog, which stays open', (tester) async {
      final fake = await _openBranches(tester);
      fake.github.writeFailures['createBranch'] = const BridgeError(
        code: 'CONFLICT',
        message: 'Reference already exists.',
      );
      await tester.tap(_in(BranchesView, 'New branch'));
      await tester.pumpAndSettle();
      await tester.enterText(_fields, 'stale/old');
      await tester.tap(_inPanel('Create branch'));
      await tester.pumpAndSettle();
      expect(_inPanel('Reference already exists.'), findsOneWidget);
    });
  });

  testWidgets('Issues and Pull requests order their buttons alike', (tester) async {
    await pumpShell(tester, backend: FakeBackend(paired: true));
    final workspace = shellWorkspace(tester);
    Future<void> refreshLeads(String add) async {
      await tester.pumpAndSettle();
      final button = find.widgetWithText(LabelButton, add);
      expect(tester.widget<LabelButton>(button).tone, ButtonTone.primary);
      expect(
        tester.getCenter(find.byType(RefreshButton)).dx,
        lessThan(tester.getCenter(button).dx),
      );
    }

    workspace.openIssues();
    await refreshLeads('New issue');
    workspace.openPulls(localSection);
    await refreshLeads('New pull request');
  });

  group('New pull request', () {
    testWidgets('opens from a branch’s row, with the branch and a title from its name', (
      tester,
    ) async {
      await _openBranches(tester);
      // feature/week already has a pull request, so only the other branch offers one.
      expect(find.text('New pull request'), findsOneWidget);
      await tester.tap(find.text('New pull request'));
      await tester.pumpAndSettle();
      expect(find.widgetWithText(LabelButton, 'main'), findsOneWidget);
      expect(find.widgetWithText(LabelButton, 'stale/old'), findsOneWidget);
      expect(tester.widget<TextField>(_fields.first).controller!.text, 'Stale/old');
    });

    testWidgets('makes the pull request and opens it beside the list', (tester) async {
      final fake = await _openBranches(tester);
      await tester.tap(find.text('New pull request'));
      await tester.pumpAndSettle();
      await tester.tap(_inPanel('Create pull request'));
      await tester.pumpAndSettle();
      expect(fake.github.createdPulls, hasLength(1));
      final made = fake.github.createdPulls.single;
      expect(
        (made.repo, made.base, made.head, made.draft),
        ('octo/notes', 'main', 'stale/old', false),
      );
      expect(made.title, 'Stale/old');
      expect(find.byType(PullsView), findsOneWidget);
      expect(find.byType(PullDetailPane), findsOneWidget);
    });

    testWidgets('can be a draft with its own title and description', (tester) async {
      final fake = await _openBranches(tester);
      await tester.tap(find.text('New pull request'));
      await tester.pumpAndSettle();
      await tester.enterText(_fields.at(0), 'Clear out old branches');
      await tester.enterText(_fields.at(1), 'Nothing uses it.');
      await tester.tap(find.byType(AppSwitch));
      await tester.pumpAndSettle();
      await tester.tap(_inPanel('Create pull request'));
      await tester.pumpAndSettle();
      final made = fake.github.createdPulls.single;
      expect(
        (made.title, made.body, made.draft),
        ('Clear out old branches', 'Nothing uses it.', true),
      );
    });

    testWidgets('a title that follows the branch stops once the user writes one', (tester) async {
      await _openBranches(tester);
      await tester.tap(find.text('New pull request'));
      await tester.pumpAndSettle();
      await tester.enterText(_fields.first, 'My own');
      await tester.tap(find.widgetWithText(LabelButton, 'stale/old'));
      await tester.pumpAndSettle();
      // The menu is above the dialog.
      await tester.tap(find.text('feature/week').last);
      await tester.pumpAndSettle();
      expect(find.widgetWithText(LabelButton, 'feature/week'), findsOneWidget);
      expect(tester.widget<TextField>(_fields.first).controller!.text, 'My own');
    });

    testWidgets('the same branch twice can’t be compared', (tester) async {
      final fake = await _openBranches(tester);
      await tester.tap(find.text('New pull request'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(LabelButton, 'stale/old'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('main').last);
      await tester.pumpAndSettle();
      expect(_inPanel('Choose two different branches.'), findsOneWidget);
      expect(_button(tester, 'Create pull request').onPressed, isNull);
      expect(fake.github.createdPulls, isEmpty);
    });

    testWidgets('asks for a title', (tester) async {
      final fake = await _openBranches(tester);
      await tester.tap(find.text('New pull request'));
      await tester.pumpAndSettle();
      await tester.enterText(_fields.first, '  ');
      await tester.tap(_inPanel('Create pull request'));
      await tester.pumpAndSettle();
      expect(_inPanel('Give the pull request a title.'), findsOneWidget);
      expect(fake.github.createdPulls, isEmpty);
    });

    testWidgets('a token without Pull requests access is told which permission to add', (
      tester,
    ) async {
      final fake = await _openBranches(tester);
      fake.github.writeFailures['createPull'] = _denied('Pull requests');
      await tester.tap(find.text('New pull request'));
      await tester.pumpAndSettle();
      await tester.tap(_inPanel('Create pull request'));
      await tester.pumpAndSettle();
      expect(find.textContaining('give it Pull requests: Read and write.'), findsOneWidget);
      expect(find.byType(PullDetailPane), findsNothing);
    });

    testWidgets('offline says so in the dialog and offers Try again', (tester) async {
      final fake = await _openPulls(tester);
      fake.github.liveOffline = true;
      await tester.tap(_in(PullsView, 'New pull request'));
      await tester.pumpAndSettle();
      expect(_inPanel('GitHub can’t be reached.'), findsOneWidget);
      fake.github.liveOffline = false;
      await tester.tap(_inPanel('Try again'));
      await tester.pumpAndSettle();
      expect(find.widgetWithText(LabelButton, 'main'), findsOneWidget);
    });

    testWidgets('no branches listed says so in the dialog and offers Try again', (tester) async {
      final fake = await _openPulls(tester);
      final branches = fake.github.branchList;
      fake.github.branchList = const [];
      await tester.tap(_in(PullsView, 'New pull request'));
      await tester.pumpAndSettle();
      expect(
        _inPanel('GitHub doesn’t list any branches of octo/notes yet. Try again in a moment.'),
        findsOneWidget,
      );
      expect(_button(tester, 'Create pull request').onPressed, isNull);
      fake.github.branchList = branches;
      await tester.tap(_inPanel('Try again'));
      await tester.pumpAndSettle();
      expect(find.widgetWithText(LabelButton, 'main'), findsOneWidget);
    });

    test('titles come from the branch name', () {
      expect(titleFromBranch('fix-share_dialog'), 'Fix share dialog');
      expect(titleFromBranch('feature/week'), 'Feature/week');
      expect(titleFromBranch('--'), '');
    });
  });

  group('The banner for a branch just pushed', () {
    FakeBackend pushedRecently() {
      final fake = FakeBackend();
      fake.github.branchList = [
        ...fake.github.branchList,
        _pushed('fix/typo', 12),
        // Pushed long ago, and one that already has a pull request.
        _pushed('old/work', 61 * 24),
        _pushed('feature/import', 5),
      ];
      return fake;
    }

    testWidgets('shows for a branch pushed in the last hour with no pull request', (tester) async {
      await _openPulls(tester, backend: pushedRecently());
      expect(_in(PullsView, 'fix/typo had recent pushes, 12 minutes ago'), findsOneWidget);
      expect(find.textContaining('old/work had'), findsNothing);
      // feature/import has an open pull request (#19, a draft).
      expect(find.textContaining('feature/import had'), findsNothing);
    });

    testWidgets('is absent when nothing was pushed lately', (tester) async {
      await _openPulls(tester);
      expect(find.textContaining('had recent pushes'), findsNothing);
    });

    testWidgets('Create pull request makes it at once with the dialog’s defaults', (tester) async {
      final fake = await _openPulls(tester, backend: pushedRecently());
      await tester.tap(_in(PullsView, 'Create pull request'));
      await tester.pumpAndSettle();
      expect(find.byType(PanelCard), findsNothing);
      final made = fake.github.createdPulls.single;
      expect(
        (made.repo, made.base, made.head, made.title, made.body, made.draft),
        ('octo/notes', 'main', 'fix/typo', 'Fix/typo', '', false),
      );
      // The new pull request is open, and its banner is gone.
      expect(find.byType(PullDetailPane), findsOneWidget);
      expect(find.textContaining('fix/typo had'), findsNothing);
    });

    testWidgets('Edit first… opens the dialog with that branch', (tester) async {
      final fake = await _openPulls(tester, backend: pushedRecently());
      await tester.tap(_in(PullsView, 'Edit first…'));
      await tester.pumpAndSettle();
      expect(fake.github.createdPulls, isEmpty);
      expect(find.widgetWithText(LabelButton, 'fix/typo'), findsOneWidget);
      await tester.tap(_inPanel('Create pull request'));
      await tester.pumpAndSettle();
      expect(fake.github.createdPulls.single.head, 'fix/typo');
      expect(find.byType(PullDetailPane), findsOneWidget);
      expect(find.textContaining('fix/typo had'), findsNothing);
    });

    testWidgets('a read-only repository opens the dialog rather than making the pull request', (
      tester,
    ) async {
      final fake = pushedRecently()..github.readOnly.add('octo/notes');
      await _openPulls(tester, backend: fake);
      await tester.tap(_in(PullsView, 'Create pull request'));
      // The dialog's lock note keeps animating, so it never settles.
      await tester.pump(const Duration(seconds: 1));
      expect(find.byType(PanelCard), findsOneWidget);
      expect(
        tester
            .widget<LabelButton>(
              find.descendant(
                of: find.byType(PanelCard),
                matching: find.widgetWithText(LabelButton, 'Create pull request'),
              ),
            )
            .onPressed,
        isNull,
      );
      expect(fake.github.createdPulls, isEmpty);
    });

    testWidgets('a refusal shows as a notice and keeps the banner', (tester) async {
      final fake = pushedRecently()..github.writeFailures['createPull'] = _denied('Pull requests');
      await _openPulls(tester, backend: fake);
      await tester.tap(_in(PullsView, 'Create pull request'));
      await tester.pumpAndSettle();
      expect(find.textContaining('give it Pull requests: Read and write.'), findsOneWidget);
      expect(fake.github.createdPulls, isEmpty);
      expect(find.textContaining('fix/typo had'), findsOneWidget);
    });

    testWidgets('with no default branch to compare with, it says so and makes nothing', (
      tester,
    ) async {
      final fake = pushedRecently();
      // The default branch can't be told.
      fake.github.branchList = [
        for (final branch in fake.github.branchList)
          BranchInfo(
            repo: branch.repo,
            name: branch.name,
            sha: branch.sha,
            committedAt: branch.committedAt,
            protected: branch.protected,
            isDefault: false,
          ),
      ];
      await _openPulls(tester, backend: fake);
      await tester.tap(_in(PullsView, 'Create pull request'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Use Edit first… to choose one.'), findsOneWidget);
      expect(fake.github.createdPulls, isEmpty);
    });

    testWidgets('with no branches listed yet, it says so rather than naming no other branch', (
      tester,
    ) async {
      final fake = await _openPulls(tester, backend: pushedRecently());
      fake.github.branchList = const [];
      await tester.tap(_in(PullsView, 'Create pull request'));
      await tester.pumpAndSettle();
      expect(find.textContaining('doesn’t list any branches of octo/notes yet'), findsOneWidget);
      expect(find.textContaining('no other branch'), findsNothing);
      expect(fake.github.createdPulls, isEmpty);
    });

    testWidgets('can be dismissed', (tester) async {
      await _openPulls(tester, backend: pushedRecently());
      await tester.tap(find.bySemanticsLabel('Dismiss'));
      await tester.pumpAndSettle();
      expect(find.textContaining('had recent pushes'), findsNothing);
    });

    testWidgets('offline shows no banner and no error', (tester) async {
      final fake = pushedRecently()
        ..github.branchFailure = const BridgeError(
          code: 'SERVER_OFFLINE',
          message: 'GitHub can’t be reached.',
        );
      await _openPulls(tester, backend: fake);
      expect(find.textContaining('had recent pushes'), findsNothing);
      expect(_in(PullsView, _week), findsOneWidget);
    });
  });

  group('A pull request’s tabs', () {
    testWidgets('are the Conversation, Commits, Checks and Files changed', (tester) async {
      await _openPull(tester);
      for (final tab in ['Conversation', 'Commits', 'Checks', 'Files changed']) {
        expect(_inPane(tab), findsWidgets, reason: tab);
      }
      expect(find.byType(PullConversation), findsOneWidget);
    });

    testWidgets('Commits lists the commits, read when first shown', (tester) async {
      await _openPull(tester);
      await _tapPane(tester, 'Commits');
      expect(_inPane('Keep all-day events'), findsOneWidget);
      expect(_inPane('Fix the week header'), findsOneWidget);
      expect(_inPane('grace · 2026-12-01T09:00:00Z · abcdef1'), findsNothing);
    });

    testWidgets('Checks lists the runs and opens one in a run tab', (tester) async {
      final fake = await _openPull(tester);
      await _tapPane(tester, 'Checks');
      expect(_inPane('Release'), findsOneWidget);
      await tester.tap(_inPane('Release'));
      await tester.pumpAndSettle();
      expect(
        shellWorkspace(tester).tabs.current.value,
        const RunDetailTarget(localSection, 'Local', 'octo/notes', 300),
      );
      expect(fake.github.jobReads, [300]);
    });

    testWidgets('Files changed is given the head the live read named', (tester) async {
      await _openPull(tester);
      await _tapPane(tester, 'Files changed');
      final tab = tester.widget<PullFilesTab>(find.byType(PullFilesTab));
      expect((tab.pull, tab.headSha), (_pull, 'f00dfeed1234'));
    });

    testWidgets('keeps what was typed when another tab is looked at', (tester) async {
      await _openPull(tester);
      await tester.enterText(find.widgetWithText(TextField, 'Write a comment'), 'Half a thought');
      await _tapPane(tester, 'Commits');
      await _tapPane(tester, 'Conversation');
      expect(find.text('Half a thought'), findsOneWidget);
    });

    testWidgets('a tab that can’t be read says so, with Try again', (tester) async {
      final fake = await _openPull(tester);
      fake.github.liveOffline = true;
      await _tapPane(tester, 'Commits');
      expect(_inPane('GitHub can’t be reached.'), findsOneWidget);
      fake.github.liveOffline = false;
      await _tapPane(tester, 'Try again');
      expect(_inPane('Keep all-day events'), findsOneWidget);
    });

    testWidgets('fit a phone, the strip scrolling sideways', (tester) async {
      await _openPull(tester, size: const Size(390, 844));
      expect(find.byType(PullDetailPane), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  });

  group('Edit, Close and Reopen', () {
    testWidgets('Edit changes the title and description, sending only what changed', (
      tester,
    ) async {
      final fake = await _openPull(tester);
      await _tapPane(tester, 'Edit');
      await tester.enterText(_fields.at(0), 'All-day events in the week view');
      await tester.tap(_inPanel('Save'));
      await tester.pumpAndSettle();
      final (pull, edit) = fake.github.pullEdits.single;
      expect(pull, _pull);
      expect((edit.title, edit.body, edit.state), ('All-day events in the week view', null, null));
      expect(_inPane('All-day events in the week view'), findsWidgets);
    });

    testWidgets('Edit with nothing changed sends nothing', (tester) async {
      final fake = await _openPull(tester);
      await _tapPane(tester, 'Edit');
      await tester.tap(_inPanel('Save'));
      await tester.pumpAndSettle();
      expect(fake.github.pullEdits, isEmpty);
      expect(find.byType(PanelCard), findsNothing);
    });

    testWidgets('Edit won’t save an empty title', (tester) async {
      final fake = await _openPull(tester);
      await _tapPane(tester, 'Edit');
      await tester.enterText(_fields.first, '');
      await tester.tap(_inPanel('Save'));
      await tester.pumpAndSettle();
      expect(_inPanel('Give the pull request a title.'), findsOneWidget);
      expect(fake.github.pullEdits, isEmpty);
    });

    testWidgets('Close and Reopen change its state on GitHub and in the list', (tester) async {
      final fake = await _openPull(tester);
      await _tapPane(tester, 'Close pull request');
      expect(fake.github.pullEdits.single.$2.state, 'closed');
      expect(_inPane('Reopen pull request'), findsOneWidget);
      expect(_inPane('This pull request is closed.'), findsOneWidget);
      // It left the open list.
      expect(find.descendant(of: find.byType(PullRow), matching: find.text(_week)), findsNothing);

      await _tapPane(tester, 'Reopen pull request');
      expect(fake.github.pullEdits.last.$2.state, 'open');
      expect(_inPane('Close pull request'), findsOneWidget);
    });

    testWidgets('a merged pull request can’t be closed', (tester) async {
      final fake = await _openPulls(tester, size: _tall);
      await tester.tap(_in(PullsView, 'Merged'));
      await tester.pumpAndSettle();
      await tester.tap(_in(PullsView, 'Peers show GitHub logins'));
      await tester.pumpAndSettle();
      expect(_inPane('Edit'), findsOneWidget);
      expect(_inPane('Close pull request'), findsNothing);
      expect(fake.github.pullEdits, isEmpty);
    });

    testWidgets('a token without Pull requests access is told which permission to add', (
      tester,
    ) async {
      final fake = await _openPull(tester);
      fake.github.writeFailures['editPull'] = _denied('Pull requests');
      await _tapPane(tester, 'Close pull request');
      expect(find.textContaining('give it Pull requests: Read and write.'), findsOneWidget);
      expect(_inPane('Close pull request'), findsOneWidget);
    });
  });

  group('The Merge box', () {
    Finder merge(String words) => find.widgetWithText(LabelButton, words);

    testWidgets('offers the repository’s methods, and merges with the head it read', (
      tester,
    ) async {
      final fake = await _openPull(tester);
      expect(find.text('Merge commit'), findsOneWidget);
      expect(find.text('Squash'), findsOneWidget);
      expect(find.text('Rebase'), findsOneWidget);
      await tester.ensureVisible(merge('Merge pull request'));
      await tester.tap(merge('Merge pull request'));
      await tester.pumpAndSettle();
      final merged = fake.github.merges.single;
      expect((merged.pull, merged.method, merged.sha), (_pull, 'merge', 'f00dfeed1234'));
      expect(merged.deleteBranch, isFalse);
      expect(_inPane('Pull request merged.'), findsOneWidget);
      expect(find.text('Merged #21.'), findsOneWidget);
    });

    testWidgets('lists only the methods the repository allows', (tester) async {
      final fake = FakeBackend()..github.liveOf[_pull] = _live(methods: ['squash']);
      await _openPull(tester, backend: fake);
      // One method needs no choosing.
      expect(find.text('Merge commit'), findsNothing);
      expect(find.text('Rebase'), findsNothing);
      expect(merge('Squash and merge'), findsOneWidget);
    });

    testWidgets('lists two when the repository allows two', (tester) async {
      final fake = FakeBackend()..github.liveOf[_pull] = _live(methods: ['merge', 'rebase']);
      await _openPull(tester, backend: fake);
      expect(find.text('Merge commit'), findsOneWidget);
      expect(find.text('Rebase'), findsOneWidget);
      expect(find.text('Squash'), findsNothing);
    });

    testWidgets('starts with the method last used on this device', (tester) async {
      final fake = FakeBackend();
      fake.device.write('github.mergeMethod', 'squash');
      await _openPull(tester, backend: fake);
      expect(merge('Squash and merge'), findsOneWidget);
      expect(merge('Merge pull request'), findsNothing);
    });

    testWidgets('ignores a last method the repository no longer allows', (tester) async {
      final fake = FakeBackend()..github.liveOf[_pull] = _live(methods: ['merge', 'rebase']);
      fake.device.write('github.mergeMethod', 'squash');
      await _openPull(tester, backend: fake);
      expect(merge('Merge pull request'), findsOneWidget);
    });

    testWidgets('remembers the method chosen', (tester) async {
      final fake = await _openPull(tester);
      await tester.ensureVisible(find.text('Rebase'));
      await tester.tap(find.text('Rebase'));
      await tester.pumpAndSettle();
      expect(fake.device.read('github.mergeMethod'), 'rebase');
      expect(merge('Rebase and merge'), findsOneWidget);
    });

    testWidgets('prefills the title and message for each method, none for a rebase', (
      tester,
    ) async {
      final fake = await _openPull(tester);
      Finder box(String text) => find.byWidgetPredicate(
        (widget) => widget is EditableText && widget.controller.text.contains(text),
      );
      expect(box('Merge pull request #21 from octo/feature/week'), findsOneWidget);
      expect(box('Week view keeps all-day events'), findsWidgets);

      await tester.ensureVisible(find.text('Squash'));
      await tester.tap(find.text('Squash'));
      await tester.pumpAndSettle();
      expect(box('Week view keeps all-day events (#21)'), findsOneWidget);
      expect(box('* Keep all-day events'), findsOneWidget);

      await tester.tap(find.text('Rebase'));
      await tester.pumpAndSettle();
      expect(find.text('Commit title'), findsNothing);
      await tester.tap(merge('Rebase and merge'));
      await tester.pumpAndSettle();
      final merged = fake.github.merges.single;
      expect((merged.method, merged.title, merged.message), ('rebase', null, null));
    });

    testWidgets('sends the title and message as edited', (tester) async {
      final fake = await _openPull(tester);
      await tester.ensureVisible(find.text('Squash'));
      await tester.tap(find.text('Squash'));
      await tester.pumpAndSettle();
      final title = find.byWidgetPredicate(
        (widget) =>
            widget is TextField &&
            (widget.controller?.text.startsWith('Week view keeps all-day events (#21)') ?? false),
      );
      await tester.enterText(title, 'Week view (#21)');
      await tester.tap(merge('Squash and merge'));
      await tester.pumpAndSettle();
      final merged = fake.github.merges.single;
      expect((merged.method, merged.title), ('squash', 'Week view (#21)'));
      expect(merged.message, contains('* Fix the week header'));
    });

    testWidgets('a message written here stays through another method, a rebase and a new head', (
      tester,
    ) async {
      final fake = await _openPull(tester);
      TextField field(String label) => tester.widget<TextField>(
        find.descendant(
          of: find.ancestor(of: find.text(label), matching: find.byType(SettingsField)),
          matching: find.byType(TextField),
        ),
      );
      String titled() => field('Commit title').controller!.text;
      String said() => field('Commit message').controller!.text;
      Future<void> choose(String method) async {
        await tester.ensureVisible(find.text(method));
        await tester.tap(find.text(method));
        await tester.pumpAndSettle();
      }

      await tester.enterText(
        find.byWidgetPredicate(
          (widget) =>
              widget is TextField &&
              widget.controller?.text == fake.github.defaultLive.mergeMessage,
        ),
        'Why it changed.',
      );
      await choose('Squash');
      // The title wasn't touched, so it follows the method.
      expect((titled(), said()), ('Week view keeps all-day events (#21)', 'Why it changed.'));
      await choose('Rebase');
      await choose('Merge commit');
      expect(
        (titled(), said()),
        ('Merge pull request #21 from octo/feature/week', 'Why it changed.'),
      );

      fake.github.writeFailures['mergePull'] = const BridgeError(
        code: 'CONFLICT',
        message: 'Head branch was modified. Review and try merging again.',
      );
      fake.github.liveOf[_pull] = _live(sha: 'new0sha5678');
      await tester.tap(merge('Merge pull request'));
      await tester.pumpAndSettle();
      expect(said(), 'Why it changed.');
      await tester.tap(merge('Merge pull request'));
      await tester.pumpAndSettle();
      expect(fake.github.merges.single.message, 'Why it changed.');
    });

    testWidgets('a message emptied on purpose stays empty', (tester) async {
      final fake = await _openPull(tester);
      await tester.enterText(
        find.byWidgetPredicate(
          (widget) =>
              widget is TextField &&
              widget.controller?.text == fake.github.defaultLive.mergeMessage,
        ),
        '',
      );
      for (final method in ['Rebase', 'Squash']) {
        await tester.ensureVisible(find.text(method));
        await tester.tap(find.text(method));
        await tester.pumpAndSettle();
      }
      await tester.tap(merge('Squash and merge'));
      await tester.pumpAndSettle();
      expect(fake.github.merges.single.message, isEmpty);
    });

    for (final reason in [
      'This branch has conflicts.',
      'Checks failed on a protected branch.',
      'A review is required.',
      'GitHub is still checking whether this can merge.',
      'Changes were requested in a review.',
    ]) {
      testWidgets('is off with “$reason” as its reason', (tester) async {
        final fake = FakeBackend()..github.liveOf[_pull] = _live(blocked: reason);
        await _openPull(tester, backend: fake);
        expect(_inPane(reason), findsOneWidget);
        expect(_button(tester, 'Merge pull request').onPressed, isNull);
        await tester.tap(merge('Merge pull request'), warnIfMissed: false);
        await tester.pumpAndSettle();
        expect(fake.github.merges, isEmpty);
      });
    }

    testWidgets('is on when nothing blocks it', (tester) async {
      await _openPull(tester);
      expect(_button(tester, 'Merge pull request').onPressed, isNotNull);
    });

    testWidgets('Check again reads what GitHub says once more', (tester) async {
      final fake = FakeBackend()
        ..github.liveOf[_pull] = _live(blocked: 'GitHub is still checking whether this can merge.');
      await _openPull(tester, backend: fake);
      expect(fake.github.liveReads, hasLength(1));
      fake.github.liveOf[_pull] = _live();
      await tester.tap(find.text('Check again'));
      await tester.pumpAndSettle();
      expect(fake.github.liveReads, hasLength(2));
      expect(_button(tester, 'Merge pull request').onPressed, isNotNull);
    });

    testWidgets('merge then delete the branch, with Restore at the head it had', (tester) async {
      final fake = await _openPull(tester);
      await tester.ensureVisible(find.byType(AppSwitch));
      await tester.tap(find.byType(AppSwitch));
      await tester.pumpAndSettle();
      await tester.tap(merge('Merge pull request'));
      await tester.pumpAndSettle();
      expect(fake.github.merges.single.deleteBranch, isTrue);
      expect(find.text('Deleted feature/week.'), findsOneWidget);
      await tester.tap(find.text('Restore'));
      await tester.pumpAndSettle();
      expect(fake.github.createdBranches, [('feature/week', 'f00dfeed1234')]);
    });

    testWidgets('offers no branch switch when the head can’t be deleted', (tester) async {
      final fake = FakeBackend()..github.liveOf[_pull] = _live(canDelete: false);
      await _openPull(tester, backend: fake);
      expect(find.text('Delete branch after merging'), findsNothing);
    });

    testWidgets('after a merge, Delete branch asks and then offers Restore', (tester) async {
      final fake = await _openPull(tester);
      await tester.tap(merge('Merge pull request'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(_inPane('Delete branch'));
      await tester.tap(_inPane('Delete branch'));
      await tester.pumpAndSettle();
      expect(fake.github.deletedBranches, isEmpty);
      await tester.tap(_inPanel('Delete branch'));
      await tester.pumpAndSettle();
      expect(fake.github.deletedBranches, ['feature/week']);
      expect(_inPane('Delete branch'), findsNothing);
      await tester.tap(find.text('Restore'));
      await tester.pumpAndSettle();
      expect(fake.github.createdBranches, [('feature/week', 'bbbbbbb2222')]);
      expect(_inPane('Delete branch'), findsOneWidget);
    });

    testWidgets('a merged pull request whose branch can’t be deleted offers no button', (
      tester,
    ) async {
      final fake = FakeBackend()..github.liveOf[_pull] = _live(canDelete: false);
      await _openPull(tester, backend: fake);
      await tester.tap(merge('Merge pull request'));
      await tester.pumpAndSettle();
      expect(_inPane('Pull request merged.'), findsOneWidget);
      expect(_inPane('Delete branch'), findsNothing);
    });

    testWidgets('a head that moved is said in GitHub’s words, and read again', (tester) async {
      final fake = await _openPull(tester);
      fake.github.writeFailures['mergePull'] = const BridgeError(
        code: 'CONFLICT',
        message: 'Head branch was modified. Review and try merging again.',
      );
      fake.github.liveOf[_pull] = _live(sha: 'new0sha5678');
      await tester.tap(merge('Merge pull request'));
      await tester.pumpAndSettle();
      expect(_inPane('Head branch was modified. Review and try merging again.'), findsOneWidget);
      expect(fake.github.liveReads, hasLength(2));
      // The next try carries the head it has now read.
      await tester.tap(merge('Merge pull request'));
      await tester.pumpAndSettle();
      expect(fake.github.merges.single.sha, 'new0sha5678');
    });

    testWidgets('a token without merge access is told which permissions to add', (tester) async {
      final fake = await _openPull(tester);
      fake.github.writeFailures['mergePull'] = const BridgeError(
        code: 'POLICY_DENIED',
        message:
            'This token can’t merge pull requests. In GitHub → Settings → Developer settings → '
            'Fine-grained tokens, give it Contents and Pull requests: Read and write.',
      );
      await tester.tap(merge('Merge pull request'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Contents and Pull requests: Read and write.'), findsOneWidget);
      expect(fake.github.merges, isEmpty);
    });

    testWidgets('a merge whose branch stayed says so, and the pull request shows merged', (
      tester,
    ) async {
      final fake = await _openPull(tester);
      fake.github.writeFailures['mergePull'] = const BridgeError(
        code: 'CONFLICT',
        message: 'Merged, but the branch wasn’t deleted.',
      );
      await tester.tap(merge('Merge pull request'));
      await tester.pumpAndSettle();
      expect(find.text('Merged, but the branch wasn’t deleted.'), findsOneWidget);
    });

    testWidgets('a closed pull request has no way to merge', (tester) async {
      await _openPulls(tester, size: _tall);
      await tester.tap(_in(PullsView, 'Closed'));
      await tester.pumpAndSettle();
      await tester.tap(_in(PullsView, 'Try a new board layout'));
      await tester.pumpAndSettle();
      expect(_inPane('This pull request is closed.'), findsOneWidget);
      expect(find.byType(MergeBox), findsOneWidget);
      expect(merge('Merge pull request'), findsNothing);
    });
  });

  group('A first live read GitHub refuses', () {
    const refusal = BridgeError(code: 'GITHUB', message: 'GitHub answered with an error (502).');
    const unread = 'Couldn’t read whether it can merge. GitHub answered with an error (502).';

    testWidgets('is said in the Merge box, and Try again reads it', (tester) async {
      final fake = FakeBackend()..github.liveRefusal = refusal;
      await _openPull(tester, backend: fake);
      expect(_inPane(unread), findsOneWidget);
      expect(_inPane('Reading whether it can merge…'), findsNothing);

      // Refused once more, it stays for another go.
      await _tapPane(tester, 'Try again');
      expect(_inPane(unread), findsOneWidget);

      fake.github.liveRefusal = null;
      await _tapPane(tester, 'Try again');
      expect(_inPane(unread), findsNothing);
      expect(_button(tester, 'Merge pull request').onPressed, isNotNull);
    });

    testWidgets('is said in Files changed, and Try again brings the diff', (tester) async {
      final fake = FakeBackend()..github.liveRefusal = refusal;
      await _openPull(tester, backend: fake);
      await _tapPane(tester, 'Files changed');
      expect(
        _inPane('Couldn’t read the changed files. GitHub answered with an error (502).'),
        findsOneWidget,
      );
      fake.github.liveRefusal = null;
      await tester.tap(_inPane('Try again').last);
      await tester.pumpAndSettle();
      expect(_inPane('lib/week.dart'), findsOneWidget);
    });

    testWidgets('gives way to the connection’s note once offline', (tester) async {
      final fake = FakeBackend()..github.liveRefusal = refusal;
      await _openPull(tester, backend: fake);
      fake.github
        ..liveRefusal = null
        ..liveOffline = true;
      await _tapPane(tester, 'Try again');
      expect(_inPane(unread), findsNothing);
      expect(_inPane('Needs a connection.'), findsNWidgets(2));
    });

    testWidgets('fits any room and text size', (tester) async {
      for (final scale in [1.0, 1.3, 1.6, 2.0]) {
        for (var width = 240.0; width <= 560; width += 20) {
          await tester.pumpWidget(
            MaterialApp(
              home: MediaQuery.withClampedTextScaling(
                minScaleFactor: scale,
                maxScaleFactor: scale,
                child: Align(
                  alignment: Alignment.topLeft,
                  child: SizedBox(
                    width: width,
                    child: BesideRetry(const FailureLine(unread), onRetry: () async {}),
                  ),
                ),
              ),
            ),
          );
          final reason = '$width at $scale';
          expect(tester.takeException(), isNull, reason: reason);
          for (final words in [unread, 'Try again']) {
            expect(
              tester.getRect(find.text(words)).right,
              lessThanOrEqualTo(width),
              reason: reason,
            );
          }
        }
      }
    });
  });

  group('Offline', () {
    testWidgets('turns every live button off with the reason, and comments still queue', (
      tester,
    ) async {
      final fake = FakeBackend();
      fake.github.liveOffline = true;
      await _openPull(tester, backend: fake);
      expect(_button(tester, 'Edit').onPressed, isNull);
      expect(_button(tester, 'Close pull request').onPressed, isNull);
      expect(_inPane('Needs a connection.'), findsWidgets);
      // The Merge box can’t say whether it may merge, and offers no merge.
      expect(find.widgetWithText(LabelButton, 'Merge pull request'), findsNothing);

      await tester.enterText(find.widgetWithText(TextField, 'Write a comment'), 'Back soon');
      await tester.tap(_inPane('Comment').last);
      await tester.pumpAndSettle();
      expect(fake.github.pullComments, [(_pull, 'Back soon')]);
      expect(fake.github.pullEdits, isEmpty);
    });

    testWidgets('a merge that finds GitHub gone turns the box off', (tester) async {
      final fake = await _openPull(tester);
      fake.github.liveOffline = true;
      await tester.tap(find.widgetWithText(LabelButton, 'Merge pull request'));
      await tester.pumpAndSettle();
      expect(_inPane('Needs a connection.'), findsWidgets);
      expect(_button(tester, 'Edit').onPressed, isNull);
      expect(fake.github.merges, isEmpty);
    });

    testWidgets('a pull request still opens, and its Files tab says why it can’t show', (
      tester,
    ) async {
      final fake = FakeBackend()..github.liveOffline = true;
      await _openPull(tester, backend: fake);
      expect(find.textContaining('Keeps all-day events in the week view.'), findsOneWidget);
      await _tapPane(tester, 'Files changed');
      expect(find.byType(PullFilesTab), findsNothing);
      expect(_inPane('Needs a connection.'), findsWidgets);
    });

    testWidgets('the buttons come back once GitHub can be reached', (tester) async {
      final fake = FakeBackend()..github.liveOffline = true;
      await _openPull(tester, backend: fake);
      expect(_button(tester, 'Edit').onPressed, isNull);
      // Closing and reopening the pull request reads it again.
      fake.github.liveOffline = false;
      await tester.tap(
        find.descendant(of: find.byType(PullDetailPane), matching: find.byIcon(AppIcons.close)),
      );
      await tester.pumpAndSettle();
      await tester.tap(_in(PullsView, _week));
      await tester.pumpAndSettle();
      expect(_button(tester, 'Edit').onPressed, isNotNull);
    });

    for (final (where, at) in [('header', 0), ('Merge box', 1)]) {
      testWidgets('Try again in the $where turns the buttons on without reopening', (tester) async {
        final fake = FakeBackend()..github.liveOffline = true;
        await _openPull(tester, backend: fake);
        // Still out of reach: the note stays, for another go.
        await tester.tap(_inPane('Try again').at(at));
        await tester.pumpAndSettle();
        expect(_inPane('Needs a connection.'), findsNWidgets(2));

        fake.github.liveOffline = false;
        await tester.tap(_inPane('Try again').at(at));
        await tester.pumpAndSettle();
        expect(_inPane('Needs a connection.'), findsNothing);
        expect(_button(tester, 'Edit').onPressed, isNotNull);
        expect(_button(tester, 'Close pull request').onPressed, isNotNull);
        expect(_button(tester, 'Merge pull request').onPressed, isNotNull);
      });
    }

    testWidgets('the note and its Try again fit narrow rooms and large text', (tester) async {
      for (final scale in [1.0, 1.3, 1.6, 2.0]) {
        // A phone's room less its margins, up to a pane's.
        for (var width = 280.0; width <= 560; width += 20) {
          await tester.pumpWidget(
            MaterialApp(
              home: MediaQuery.withClampedTextScaling(
                minScaleFactor: scale,
                maxScaleFactor: scale,
                child: Center(
                  child: SizedBox(
                    width: width,
                    child: NeedsConnectionNote(onRetry: () async {}),
                  ),
                ),
              ),
            ),
          );
          await tester.pumpAndSettle();
          final reason = '$width at $scale';
          expect(tester.takeException(), isNull, reason: reason);
          // The far edges count as inside.
          final note = tester.getRect(find.byType(NeedsConnectionNote)).inflate(0.5);
          for (final words in ['Needs a connection.', 'Try again']) {
            final shown = tester.getRect(find.text(words));
            expect(note.contains(shown.topLeft), isTrue, reason: '$words, $reason');
            expect(note.contains(shown.bottomRight), isTrue, reason: '$words, $reason');
          }
        }
      }
    });

    testWidgets('Try again in Files changed brings the diff', (tester) async {
      final fake = FakeBackend()..github.liveOffline = true;
      await _openPull(tester, backend: fake);
      await _tapPane(tester, 'Files changed');
      fake.github.liveOffline = false;
      await tester.tap(_inPane('Try again').last);
      await tester.pumpAndSettle();
      expect(_inPane('lib/week.dart'), findsOneWidget);
    });

    testWidgets('Refresh turns the buttons back on too', (tester) async {
      final fake = FakeBackend()..github.liveOffline = true;
      await _openPull(tester, backend: fake);
      fake.github.liveOffline = false;
      await _refreshAll(tester, fake);
      expect(_button(tester, 'Edit').onPressed, isNotNull);
      expect(_button(tester, 'Merge pull request').onPressed, isNotNull);
      expect(fake.github.liveReads, hasLength(1));
    });

    testWidgets('a sync that can’t reach GitHub leaves the open diff in place', (tester) async {
      final fake = await _openPull(tester);
      await _tapPane(tester, 'Files changed');
      fake.github.liveOffline = true;
      await _refreshAll(tester, fake);
      expect(_button(tester, 'Edit').onPressed, isNull);
      expect(_inPane('lib/week.dart'), findsOneWidget);
    });

    testWidgets('a comment GitHub couldn’t be reached for is sent by Try again', (tester) async {
      final fake = await _openPull(tester);
      await _tapPane(tester, 'Files changed');
      await _writeOnLine(tester, 'Use a const.');
      fake.github.liveOffline = true;
      await _tapPane(tester, 'Add single comment');
      expect(fake.github.singleComments, isEmpty);
      expect(_inCard<ComposerCard>('Try again'), findsOneWidget);

      fake.github.liveOffline = false;
      await tester.tap(_inCard<ComposerCard>('Try again'));
      await tester.pumpAndSettle();
      expect(fake.github.singleComments.single.$3.body, 'Use a const.');
      expect(find.byType(ComposerCard), findsNothing);
      expect(_inPane('Needs a connection'), findsNothing);
    });

    testWidgets('Try again in the review bar asks GitHub and posts nothing', (tester) async {
      final fake = await _openPull(tester);
      await _tapPane(tester, 'Files changed');
      await _writeOnLine(tester, 'Use a const.');
      fake.github.liveOffline = true;
      await _tapPane(tester, 'Add single comment');

      fake.github.liveOffline = false;
      await tester.tap(
        find.descendant(of: find.byType(ReviewBar), matching: find.text('Try again')),
      );
      await tester.pumpAndSettle();
      expect(_button(tester, 'Finish review').onPressed, isNotNull);
      expect(_button(tester, 'Add single comment').onPressed, isNotNull);
      expect(fake.github.singleComments, isEmpty);
      expect(find.text('Use a const.'), findsOneWidget);
    });

    testWidgets('a review GitHub couldn’t be reached for is sent by Try again', (tester) async {
      final fake = await _openPull(tester);
      await _tapPane(tester, 'Files changed');
      await _writeOnLine(tester, 'Use a const.');
      await _tapPane(tester, 'Add to review');
      await _tapPane(tester, 'Finish review');
      fake.github.liveOffline = true;
      await tester.tap(_inPanel('Submit review'));
      await tester.pumpAndSettle();
      expect(fake.github.reviews, isEmpty);

      fake.github.liveOffline = false;
      await tester.tap(_inPanel('Try again'));
      await tester.pumpAndSettle();
      expect(fake.github.reviews.single.$4.single.body, 'Use a const.');
      expect(find.byType(PanelCard), findsNothing);
    });

    testWidgets('a reply GitHub couldn’t be reached for is sent by Try again', (tester) async {
      final fake = FakeBackend()..github.lineCommentList = [_question];
      await _openPull(tester, backend: fake);
      await _tapPane(tester, 'Files changed');
      await _tapPane(tester, 'Reply');
      await tester.enterText(_fieldOf<ThreadCard>(), 'Because a week.');
      await tester.pumpAndSettle();
      fake.github.liveOffline = true;
      await tester.tap(_inCard<ThreadCard>('Reply'));
      await tester.pumpAndSettle();
      expect(fake.github.replies, isEmpty);

      fake.github.liveOffline = false;
      await tester.tap(_inCard<ThreadCard>('Try again'));
      await tester.pumpAndSettle();
      expect(fake.github.replies, [(_pull, 7, 'Because a week.')]);
      expect(_fieldOf<ThreadCard>(), findsNothing);
    });
  });

  group('A review being written', () {
    Future<FakeBackend> openFiles(WidgetTester tester, {FakeBackend? backend}) async {
      final fake = await _openPull(tester, backend: backend);
      await _tapPane(tester, 'Files changed');
      return fake;
    }

    // Looks at Tasks, then comes back to the pull request's files.
    Future<void> leaveAndReturn(WidgetTester tester) async {
      shellWorkspace(tester).openTasks();
      await tester.pumpAndSettle();
      expect(find.byType(PullFilesTab), findsNothing);
      shellWorkspace(tester).openPulls(localSection);
      await tester.pumpAndSettle();
      await _tapPane(tester, 'Files changed');
    }

    testWidgets('keeps its waiting comments when another tab is looked at', (tester) async {
      final fake = await openFiles(tester);
      await _writeOnLine(tester, 'Use a const.');
      await _tapPane(tester, 'Add to review');
      await leaveAndReturn(tester);
      expect(_inPane('1 pending comment'), findsOneWidget);
      expect(_inPane('Use a const.'), findsOneWidget);

      await _tapPane(tester, 'Finish review');
      await tester.tap(_inPanel('Submit review'));
      await tester.pumpAndSettle();
      expect(fake.github.reviews.single.$4.single.body, 'Use a const.');

      // Sent, so it isn't waiting again on the next visit.
      await leaveAndReturn(tester);
      expect(_inPane('1 pending comment'), findsNothing);
      expect(find.byType(PendingCard), findsNothing);
    });

    testWidgets('keeps them when another pull request is looked at', (tester) async {
      await openFiles(tester);
      await _writeOnLine(tester, 'Use a const.');
      await _tapPane(tester, 'Add to review');
      final pulls = shellWorkspace(tester).pullsOf(localSection);
      pulls.selected.value = 'octo/notes#19';
      await tester.pumpAndSettle();
      await _tapPane(tester, 'Files changed');
      expect(_inPane('1 pending comment'), findsNothing);

      pulls.selected.value = _pull;
      await tester.pumpAndSettle();
      await _tapPane(tester, 'Files changed');
      expect(_inPane('1 pending comment'), findsOneWidget);
    });

    testWidgets('doesn’t bring back a comment that was taken back', (tester) async {
      await openFiles(tester);
      await _writeOnLine(tester, 'Never mind.');
      await _tapPane(tester, 'Add to review');
      await leaveAndReturn(tester);
      await tester.tap(find.bySemanticsLabel('Remove pending comment'));
      await tester.pumpAndSettle();
      await leaveAndReturn(tester);
      expect(find.byType(PendingCard), findsNothing);
    });

    testWidgets('keeps the words in an open box, without taking the keyboard', (tester) async {
      await openFiles(tester);
      await _writeOnLine(tester, 'Half a thought');
      await leaveAndReturn(tester);
      final box = tester.widget<TextField>(_fieldOf<ComposerCard>());
      expect(box.controller!.text, 'Half a thought');
      expect(
        tester
            .state<EditableTextState>(
              find.descendant(of: _fieldOf<ComposerCard>(), matching: find.byType(EditableText)),
            )
            .widget
            .focusNode
            .hasFocus,
        isFalse,
      );

      // What is added after coming back is kept as well.
      await tester.enterText(_fieldOf<ComposerCard>(), 'Half a thought, and more');
      await leaveAndReturn(tester);
      expect(_inCard<ComposerCard>('Half a thought, and more'), findsOneWidget);

      await tester.tap(_inCard<ComposerCard>('Cancel'));
      await tester.pumpAndSettle();
      await leaveAndReturn(tester);
      expect(find.byType(ComposerCard), findsNothing);
    });

    testWidgets('keeps a reply being written', (tester) async {
      final fake = FakeBackend()..github.lineCommentList = [_question];
      await openFiles(tester, backend: fake);
      await _tapPane(tester, 'Reply');
      await tester.enterText(_fieldOf<ThreadCard>(), 'Because a week.');
      await leaveAndReturn(tester);
      expect(_inCard<ThreadCard>('Because a week.'), findsOneWidget);
      await tester.tap(_inCard<ThreadCard>('Reply'));
      await tester.pumpAndSettle();
      expect(fake.github.replies, [(_pull, 7, 'Because a week.')]);
    });

    testWidgets('says on return why a comment sent on the way out didn’t go', (tester) async {
      final fake = await openFiles(tester);
      await _writeOnLine(tester, 'Use a const.');
      fake.github.writeFailures['lineComment'] = _denied('Pull requests');
      await tester.tap(_inCard<ComposerCard>('Add single comment'));
      await leaveAndReturn(tester);
      expect(_inCard<ComposerCard>('Use a const.'), findsOneWidget);
      expect(find.textContaining('give it Pull requests: Read and write.'), findsOneWidget);
    });

    testWidgets('is set apart when the head moves and its line goes', (tester) async {
      final fake = await openFiles(tester);
      await _writeOnLine(tester, 'Use a const.');
      await _tapPane(tester, 'Add to review');
      fake.github.liveOf[_pull] = _live(sha: 'new0sha5678');
      fake.github.pullFileList = const [];
      await leaveAndReturn(tester);
      expect(_inPane('Use a const.'), findsOneWidget);
      expect(_inPane('Not sent: its line changed'), findsOneWidget);
      expect(_inPane('New commits were pushed. This is the new diff.'), findsOneWidget);

      await _tapPane(tester, 'Discard');
      await tester.tap(find.widgetWithText(LabelButton, 'Discard').last);
      await tester.pumpAndSettle();
      expect(_inPane('No files changed.'), findsOneWidget);
    });

    testWidgets('keeps a waiting comment in sight in a long file', (tester) async {
      final fake = FakeBackend()..github.pullFileList = [bigDiffFile('long.dart', 401)];
      await openFiles(tester, backend: fake);
      await _tapPane(tester, 'Load diff');
      await _writeOnLine(tester, 'Up here.', number: 4);
      await _tapPane(tester, 'Add to review');
      await leaveAndReturn(tester);
      expect(_inPane('Up here.'), findsOneWidget);
    });

    testWidgets('the comment box and what GitHub answers fit every width and text size', (
      tester,
    ) async {
      final fake = await pumpShell(tester);
      final workspace = shellWorkspace(tester);
      // The tab alone: the pages round it have widths of their own to answer for.
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Padding(
              padding: const EdgeInsets.all(16),
              child: PullFilesTab(workspace: workspace, pull: _pull, headSha: 'f00dfeed1234'),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await _writeOnLine(tester, 'Use a const.');
      fake.github.liveOffline = true;
      await tester.tap(_inCard<ComposerCard>('Add single comment'));
      await tester.pumpAndSettle();
      addTearDown(tester.platformDispatcher.clearAllTestValues);
      for (final scale in [1.0, 1.3, 1.6, 2.0]) {
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        for (var width = 320.0; width <= 2560; width += 80) {
          tester.view.physicalSize = Size(width, 1800);
          await tester.pumpAndSettle();
          final reason = '$width at $scale';
          expect(tester.takeException(), isNull, reason: reason);
          final card = tester.getRect(find.byType(ComposerCard));
          for (final words in ['Add single comment', 'Try again']) {
            final button = tester.getRect(_inCard<ComposerCard>(words));
            expect(card.contains(button.topLeft), isTrue, reason: '$words, $reason');
            expect(card.contains(button.bottomRight), isTrue, reason: '$words, $reason');
          }
          // The words being written stay readable: a line of them at the least.
          expect(
            tester.getSize(_fieldOf<ComposerCard>()).height,
            greaterThan(30 * scale),
            reason: reason,
          );
        }
      }
    });
  });
}
