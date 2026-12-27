// The read-only lock in GitHub's views (github-lock plan): one slim bar above each view, and
// every write control off, with the reason, while its repository is read only. Unlocking turns
// them on; an editable repository shows no bar.
import 'package:cortexmd/src/rust/api/github_live.dart';
import 'package:cortexmd/src/rust/api/github.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/github/admin_view.dart';
import 'package:cortexmd/src/ui/github/issue_detail.dart';
import 'package:cortexmd/src/ui/github/issue_pickers.dart';
import 'package:cortexmd/src/ui/github/issue_title.dart';
import 'package:cortexmd/src/ui/github/issues_view.dart';
import 'package:cortexmd/src/ui/github/lock_parts.dart';
import 'package:cortexmd/src/ui/github/pull_detail.dart';
import 'package:cortexmd/src/ui/github/pulls_view.dart';
import 'package:cortexmd/src/ui/github/run_detail.dart';
import 'package:cortexmd/src/ui/kit/held_draggable.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _repo = 'octo/notes';
const _tall = Size(1440, 1800);

// A backend whose `octo/notes` is read only until unlocked.
FakeBackend _locked() => FakeBackend()..github.readOnly.add(_repo);

Future<FakeBackend> _openIssues(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = await pumpShell(tester, backend: backend, size: _tall);
  shellWorkspace(tester).openIssues();
  await tester.pumpAndSettle();
  return fake;
}

Future<void> _openIssue(WidgetTester tester) async {
  await tester.tap(find.text('Ship the Issues board'));
  await tester.pumpAndSettle();
}

Future<FakeBackend> _openPull(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = await pumpShell(tester, backend: backend, size: _tall);
  shellWorkspace(tester).openPulls(localSection);
  await tester.pumpAndSettle();
  await tester.tap(find.text('Week view keeps all-day events'));
  await tester.pumpAndSettle();
  return fake;
}

Future<FakeBackend> _openRun(WidgetTester tester, FakeBackend fake) async {
  await pumpShell(tester, backend: fake);
  shellWorkspace(tester).openRun(localSection, _repo, 301, 'CI');
  await tester.pumpAndSettle();
  return fake;
}

Future<FakeBackend> _openAdmin(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = await _openIssues(tester, backend: backend);
  await tester.tap(find.widgetWithText(LabelButton, 'Manage repository'));
  await tester.pumpAndSettle();
  return fake;
}

// The labelled button inside `view`.
Finder _button(Type view, String label) =>
    find.descendant(of: find.byType(view), matching: find.widgetWithText(LabelButton, label));

bool _isOn(WidgetTester tester, Finder button) =>
    tester.widget<LabelButton>(button).onPressed != null;

Finder _inBar(String text) => find.descendant(of: find.byType(LockBar), matching: find.text(text));

JobInfo _job(int id, String name) => JobInfo(
  id: id,
  name: name,
  status: 'completed',
  conclusion: 'failure',
  durationSecs: 40,
  steps: [StepInfo(number: 1, name: 'Run tests', status: 'completed', conclusion: 'failure')],
  url: 'https://github.com/octo/notes/actions/runs/301/job/$id',
);

void main() {
  group('Issues', () {
    testWidgets('a read-only repository turns New issue off, and Unlock turns it on', (
      tester,
    ) async {
      final fake = await _openIssues(tester, backend: _locked());
      expect(_inBar('Read only'), findsOneWidget);
      expect(_isOn(tester, _button(IssuesView, 'New issue')), isFalse);

      await tester.tap(_inBar('Unlock for 30 min'));
      await tester.pumpAndSettle();
      expect(fake.github.lockCalls, ['unlock $_repo']);
      expect(_isOn(tester, _button(IssuesView, 'New issue')), isTrue);
      expect(find.textContaining('Editable for'), findsOneWidget);

      // Locking again leaves no unlock timer behind.
      await tester.tap(_inBar('Lock now'));
      await tester.pumpAndSettle();
      expect(fake.github.lockCalls, ['unlock $_repo', 'lock $_repo']);
      expect(_isOn(tester, _button(IssuesView, 'New issue')), isFalse);
    });

    testWidgets('an editable repository shows no bar and New issue is on', (tester) async {
      await _openIssues(tester);
      expect(find.byType(LockBar), findsOneWidget);
      expect(find.text('Unlock for 30 min'), findsNothing);
      expect(find.text('Read only'), findsNothing);
      expect(_isOn(tester, _button(IssuesView, 'New issue')), isTrue);
    });

    testWidgets('an open issue can’t be closed, commented on or edited', (tester) async {
      await _openIssues(tester, backend: _locked());
      await _openIssue(tester);

      expect(_isOn(tester, _button(IssueDetailPane, 'Close issue')), isFalse);
      expect(_isOn(tester, _button(IssueDetailPane, 'Comment')), isFalse);
      // The title is words, and the fields can't be changed.
      expect(tester.widget<IssueTitle>(find.byType(IssueTitle)).editable, isFalse);
      expect(
        find.descendant(of: find.byType(IssueTitle), matching: find.byType(Pressable)),
        findsNothing,
      );
      for (final row in tester.widgetList<IssueFieldRow>(find.byType(IssueFieldRow))) {
        expect(row.editable, isFalse);
      }
    });

    testWidgets('Undo of Close doesn’t reopen once the repository is read only again', (
      tester,
    ) async {
      final fake = await _openIssues(tester, backend: _locked());
      await tester.tap(_inBar('Unlock for 30 min'));
      await tester.pumpAndSettle();
      await _openIssue(tester);
      await tester.tap(_button(IssueDetailPane, 'Close issue'));
      await tester.pumpAndSettle();
      expect(fake.github.edits.map((edit) => edit.$2.state), ['closed']);

      await tester.tap(_inBar('Lock now'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(fake.github.edits.map((edit) => edit.$2.state), ['closed']);
      expect(
        find.text('Couldn’t reopen #9. $_repo is read only again. Unlock it to reopen.'),
        findsOneWidget,
      );
    });

    testWidgets('an editable repository’s issue can be closed, commented on and renamed', (
      tester,
    ) async {
      await _openIssues(tester);
      await _openIssue(tester);

      expect(_isOn(tester, _button(IssueDetailPane, 'Close issue')), isTrue);
      expect(_isOn(tester, _button(IssueDetailPane, 'Comment')), isTrue);
      expect(tester.widget<IssueTitle>(find.byType(IssueTitle)).editable, isTrue);
      for (final row in tester.widgetList<IssueFieldRow>(find.byType(IssueFieldRow))) {
        expect(row.editable, isTrue);
      }
    });

    testWidgets('a Board card doesn’t drag while its repository is read only', (tester) async {
      final fake = await _openIssues(tester, backend: _locked());
      await tester.tap(find.descendant(of: find.byType(IssuesView), matching: find.text('Board')));
      await tester.pumpAndSettle();

      expect(find.byType(HeldDraggable<IssueSummary>), findsNothing);
      final card = find.text('Calendar week view drops all-day events');
      await tester.drag(
        card,
        tester.getCenter(find.text('Done  1')) - tester.getCenter(card) + const Offset(0, 40),
      );
      await tester.pumpAndSettle();
      expect(fake.github.statusMoves, isEmpty);
      expect(find.text('Todo  2'), findsOneWidget);
    });

    testWidgets('a Board card drags again once its repository is editable', (tester) async {
      await _openIssues(tester);
      await tester.tap(find.descendant(of: find.byType(IssuesView), matching: find.text('Board')));
      await tester.pumpAndSettle();
      expect(find.byType(HeldDraggable<IssueSummary>), findsWidgets);
    });

    testWidgets('New issue can’t be made in a read-only repository of several', (tester) async {
      final fake = FakeBackend()
        ..github.repos = ['octo/api', _repo]
        ..github.readOnly.add('octo/api');
      await _openIssues(tester, backend: fake);
      // One of the two takes writes, so New issue is on and starts there.
      await tester.tap(_button(IssuesView, 'New issue'));
      await tester.pumpAndSettle();
      expect(_isOn(tester, _button(PanelCard, 'Create issue')), isTrue);

      await tester.tap(find.descendant(of: find.byType(PanelCard), matching: find.text(_repo)));
      await tester.pumpAndSettle();
      await tester.tap(find.text('octo/api').last);
      await tester.pumpAndSettle();
      expect(_isOn(tester, _button(PanelCard, 'Create issue')), isFalse);
      expect(find.text('octo/api is read only. Unlock it to make changes.'), findsOneWidget);
    });
  });

  group('Pull requests', () {
    testWidgets('Merge, Edit and Close are off, and the bar offers the unlock', (tester) async {
      await _openPull(tester, backend: _locked());
      expect(_inBar('Read only'), findsOneWidget);
      expect(_isOn(tester, _button(PullsView, 'New pull request')), isFalse);
      expect(_isOn(tester, _button(PullDetailPane, 'Merge pull request')), isFalse);
      expect(_isOn(tester, _button(PullDetailPane, 'Edit')), isFalse);
      expect(_isOn(tester, _button(PullDetailPane, 'Close pull request')), isFalse);
      expect(_isOn(tester, _button(PullDetailPane, 'Comment')), isFalse);
    });

    testWidgets('an editable repository’s pull request can be merged', (tester) async {
      await _openPull(tester);
      expect(find.text('Unlock for 30 min'), findsNothing);
      expect(_isOn(tester, _button(PullsView, 'New pull request')), isTrue);
      expect(_isOn(tester, _button(PullDetailPane, 'Merge pull request')), isTrue);
    });
  });

  group('CI runs', () {
    FakeBackend withJobs() {
      final fake = _locked();
      fake.github.jobsOf[301] = [_job(7001, 'build')];
      return fake;
    }

    testWidgets('Re-run is off in a read-only repository', (tester) async {
      await _openRun(tester, withJobs());
      expect(_inBar('Read only'), findsOneWidget);
      expect(_isOn(tester, _button(RunDetailView, 'Re-run all jobs')), isFalse);
      expect(_isOn(tester, _button(RunDetailView, 'Re-run failed jobs')), isFalse);
    });

    testWidgets('Re-run is on in an editable repository', (tester) async {
      final fake = withJobs()..github.readOnly.clear();
      await _openRun(tester, fake);
      expect(find.text('Unlock for 30 min'), findsNothing);
      expect(_isOn(tester, _button(RunDetailView, 'Re-run all jobs')), isTrue);
      expect(_isOn(tester, _button(RunDetailView, 'Re-run failed jobs')), isTrue);
    });
  });

  group('Manage repository', () {
    testWidgets('writes are off while the lists stay readable', (tester) async {
      await _openAdmin(tester, backend: _locked());
      expect(find.descendant(of: find.byType(AdminView), matching: find.byType(LockBar)), findsOne);
      expect(_inBar('Read only'), findsOneWidget);
      expect(find.text('DEPLOY_KEY'), findsOneWidget);
      expect(_isOn(tester, _button(AdminView, 'Add secret')), isFalse);
      for (final delete in tester.widgetList<LabelButton>(
        find.descendant(
          of: find.byType(AdminView),
          matching: find.widgetWithText(LabelButton, 'Delete…'),
        ),
      )) {
        expect(delete.onPressed, isNull);
      }
    });

    testWidgets('writes are on in an editable repository', (tester) async {
      await _openAdmin(tester);
      expect(find.text('Unlock for 30 min'), findsNothing);
      expect(_isOn(tester, _button(AdminView, 'Add secret')), isTrue);
    });
  });
}
