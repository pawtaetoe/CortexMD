// The Issues view and the repository admin screens over fakes (docs/04 §3–§5), with their
// render scope (docs/05 §6).
import 'dart:async';

import 'package:cortexmd/src/core/presence.dart';
import 'package:cortexmd/src/rust/api/github.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/choice_strip.dart';
import 'package:cortexmd/src/ui/kit/chosen_row.dart';
import 'package:cortexmd/src/ui/github/admin_details.dart';
import 'package:cortexmd/src/ui/github/admin_view.dart';
import 'package:cortexmd/src/ui/github/issue_parts.dart';
import 'package:cortexmd/src/ui/github/issues_view.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/selector.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/kit/skeleton.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/fake_github.dart';
import 'support/shell_harness.dart';

// Opens Issues as the palette and Settings do.
Future<FakeBackend> _openIssues(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = await pumpShell(tester, backend: backend);
  tester.widget<Shell>(find.byType(Shell)).workspace.openIssues();
  await tester.pumpAndSettle();
  return fake;
}

// A label inside the Issues view, apart from the sidebar's own rows of the same name.
Finder _inIssues(String text) =>
    find.descendant(of: find.byType(IssuesView), matching: find.text(text));

Future<FakeBackend> _openAdmin(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = await _openIssues(tester, backend: backend);
  await tester.tap(_inIssues('Manage repository'));
  await tester.pumpAndSettle();
  return fake;
}

void main() {
  group('Issues', () {
    testWidgets('lists the open issues from the mirror, then the closed ones', (tester) async {
      await _openIssues(tester);
      expect(find.byType(IssueRow), findsNWidgets(5));
      expect(find.text('Old sync bug'), findsNothing);

      await tester.tap(find.text('Closed'));
      await tester.pumpAndSettle();
      expect(find.byType(IssueRow), findsOneWidget);
      expect(find.text('Old sync bug'), findsOneWidget);
    });

    testWidgets('without a token it says where to add one', (tester) async {
      final fake = FakeBackend();
      fake.github.token = 'none';
      await _openIssues(tester, backend: fake);
      expect(
        _inIssues('Add a GitHub token in Settings → GitHub to bring in issues.'),
        findsOneWidget,
      );
      await tester.tap(find.text('Open Settings'));
      await tester.pumpAndSettle();
      expect(find.byType(SettingsView), findsOneWidget);
      expect(find.text('Make a token on GitHub'), findsOneWidget);
    });

    testWidgets('with no repositories linked it says where to link one', (tester) async {
      final fake = FakeBackend();
      fake.github.repos = [];
      await _openIssues(tester, backend: fake);
      expect(
        _inIssues('No repositories are linked here. Link one from this section’s ⋯ menu.'),
        findsOneWidget,
      );
      expect(find.text('Open Settings'), findsNothing);
    });

    testWidgets('opening the Board rebuilds the listing alone', (tester) async {
      await _openIssues(tester);

      final counts = BuildCounts()..start();
      await tester.tap(_inIssues('Board'));
      await tester.pumpAndSettle();
      counts.stop();

      expect(find.text('In progress  2'), findsOneWidget);
      // Todo 2, In progress 2, Done 1.
      expect(counts.of(IssueCard), 5);
      expect(counts.of(IssueRow), 0);
      expect(counts.of(IssuesView), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(TabStrip), 0);
      expect(counts.of(MainArea), 0);
    });

    testDesktop('a Board card dragged to another column moves there at once', (tester) async {
      final fake = await _openIssues(tester);
      await tester.tap(_inIssues('Board'));
      await tester.pumpAndSettle();

      final card = find.text('Calendar week view drops all-day events');
      final gesture = await tester.startGesture(tester.getCenter(card));
      await tester.pump(const Duration(milliseconds: 50));
      final done = tester.getCenter(find.text('Done  1'));
      await gesture.moveTo(done.translate(0, 40));
      await tester.pump();
      // Hovering tints the column alone: no card, row or listing redraws.
      final counts = BuildCounts()..start();
      await gesture.moveTo(done.translate(10, 60));
      await tester.pump();
      counts.stop();
      expect(counts.of(IssueCard), 0);
      expect(counts.of(IssuesListing), 0);

      final dropping = BuildCounts()..start();
      await gesture.up();
      await tester.pump();
      dropping.stop();
      // The Board's columns redraw with the card in its new place, marked as waiting; the
      // view around them doesn't.
      expect(find.text('Done  2'), findsOneWidget);
      expect(find.text('Todo  1'), findsOneWidget);
      expect(dropping.of(IssueCard), 5);
      expect(dropping.of(IssuesListing), 0);
      expect(dropping.of(IssuesView), 0);
      expect(dropping.of(Sidebar), 0);
      expect(dropping.of(TabStrip), 0);
      await tester.pumpAndSettle();
      expect(fake.github.statusMoves, [('octo/notes#12', 'Done')]);
      expect(
        find.text('Moving #12 to Done. It reaches GitHub the next time it syncs.'),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: find.ancestor(of: card, matching: find.byType(IssueCard)),
          matching: find.byType(PendingMark),
        ),
        findsOneWidget,
      );
    });

    testDesktop('a card that can’t move goes back and says why', (tester) async {
      final fake = FakeBackend();
      fake.github.failStatus = 'The project can’t be changed with this token.';
      await _openIssues(tester, backend: fake);
      await tester.tap(_inIssues('Board'));
      await tester.pumpAndSettle();

      await tester.drag(
        find.text('Calendar week view drops all-day events'),
        tester.getCenter(find.text('Done  1')) -
            tester.getCenter(find.text('Calendar week view drops all-day events')) +
            const Offset(0, 40),
      );
      await tester.pumpAndSettle();
      expect(fake.github.statusMoves, isEmpty);
      expect(find.text('Todo  2'), findsOneWidget);
      expect(find.text('Done  1'), findsOneWidget);
      expect(
        find.text('Couldn’t move #12 to Done. The project can’t be changed with this token.'),
        findsOneWidget,
      );
    });

    testWidgets('selecting an issue redraws its row and opens it beside the list', (tester) async {
      await _openIssues(tester);

      final counts = BuildCounts()..start();
      await tester.tap(find.text('Ship the Issues board'));
      await tester.pumpAndSettle();
      counts.stop();

      expect(
        find.text('Steps to see it:\n\n1. Open the calendar.\n2. Switch to Week.'),
        findsOneWidget,
      );
      expect(counts.of(ValueSelector<String?, bool>), 1);
      expect(counts.of(IssueRow), 0);
      expect(counts.of(IssuesListing), 0);
    });

    testWidgets('closing an issue queues the edit', (tester) async {
      final fake = await _openIssues(tester);
      await tester.tap(find.text('Ship the Issues board'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Close issue'));
      await tester.pumpAndSettle();

      expect(fake.github.edits.single.$1, 'octo/notes#9');
      expect(fake.github.edits.single.$2.state, 'closed');
      expect(find.text('Closing #9. It reaches GitHub the next time it syncs.'), findsOneWidget);
    });

    testWidgets('closing needs no question, and Undo reopens the issue', (tester) async {
      final fake = await _openIssues(tester);
      await tester.tap(find.text('Ship the Issues board'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Close issue'));
      await tester.pumpAndSettle();
      expect(find.text('Undo'), findsOneWidget);

      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(fake.github.edits.map((edit) => (edit.$1, edit.$2.state)), [
        ('octo/notes#9', 'closed'),
        ('octo/notes#9', 'open'),
      ]);
      expect(find.text('Reopening #9. It reaches GitHub the next time it syncs.'), findsOneWidget);
      expect(find.text('Undo'), findsNothing);
    });

    testWidgets('reopening an issue offers no Undo', (tester) async {
      final fake = await _openIssues(tester);
      await tester.tap(find.text('Closed'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Old sync bug'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Reopen issue'));
      await tester.pumpAndSettle();
      expect(fake.github.edits.single.$2.state, 'open');
      expect(find.text('Undo'), findsNothing);
    });

    testWidgets('a refused comment says why and keeps its text to copy', (tester) async {
      final fake = FakeBackend();
      fake.github.changes = const [
        QueuedChange(
          opId: 'op-6',
          kind: 'comment',
          status: 'failed',
          text: 'A long careful reply',
          error: 'Resource not accessible',
          conflicts: [],
        ),
      ];
      await _openIssues(tester, backend: fake);
      await tester.tap(find.text('Ship the Issues board'));
      await tester.pumpAndSettle();

      expect(find.text('A change couldn’t be sent. Resource not accessible'), findsOneWidget);
      expect(find.widgetWithText(SelectableText, 'A long careful reply'), findsOneWidget);
    });

    testWidgets('a conflicted edit names both sides and keeps mine', (tester) async {
      final fake = FakeBackend();
      fake.github.changes = const [
        QueuedChange(
          opId: 'op-7',
          kind: 'edit_issue',
          status: 'conflict',
          conflicts: [ChangeConflict(field: 'title', mine: 'Ship it', theirs: 'Ship the board')],
        ),
      ];
      await _openIssues(tester, backend: fake);
      await tester.tap(find.text('Ship the Issues board'));
      await tester.pumpAndSettle();

      expect(
        find.text(
          'GitHub changed the title while your edit waited. Yours: Ship it. GitHub’s: Ship the board.',
        ),
        findsOneWidget,
      );
      await tester.tap(find.text('Send my edit'));
      await tester.pumpAndSettle();
      expect(fake.github.resolved, [('op-7', true)]);
    });

    testWidgets('a conflict names a field in plain words, or as GitHub does when unknown', (
      tester,
    ) async {
      final fake = FakeBackend();
      fake.github.changes = const [
        QueuedChange(
          opId: 'op-8',
          kind: 'edit_issue',
          status: 'conflict',
          conflicts: [
            ChangeConflict(field: 'body', mine: 'Mine', theirs: 'Theirs'),
            ChangeConflict(field: 'state', mine: 'closed', theirs: 'open'),
            ChangeConflict(field: 'milestone', mine: 'v2', theirs: 'v3'),
          ],
        ),
      ];
      await _openIssues(tester, backend: fake);
      await tester.tap(find.text('Ship the Issues board'));
      await tester.pumpAndSettle();

      expect(find.textContaining('GitHub changed the description while'), findsOneWidget);
      expect(find.textContaining('GitHub changed the status while'), findsOneWidget);
      expect(find.textContaining('GitHub changed the milestone while'), findsOneWidget);
      expect(find.textContaining('the body'), findsNothing);
    });

    testWidgets('an issue row is announced as its number, title and state', (tester) async {
      final semantics = tester.ensureSemantics();
      await _openIssues(tester);

      final row = find.ancestor(
        of: find.text('Share dialog: copy link twice'),
        matching: find.byType(Pressable),
      );
      final label = tester.getSemantics(row).label;
      expect(label, startsWith('#11, Share dialog: copy link twice, open'));
      expect(RegExp('copy link twice').allMatches(label), hasLength(1));
      semantics.dispose();
    });

    testWidgets('the open Board card has a bar as well as its fill', (tester) async {
      await _openIssues(tester);
      await tester.tap(_inIssues('Board'));
      await tester.pumpAndSettle();
      final cards = find.byType(IssueCard);
      Iterable<bool> barred() => tester
          .widgetList<ChosenBar>(find.descendant(of: cards, matching: find.byType(ChosenBar)))
          .map((each) => each.chosen);
      expect(barred(), everyElement(isFalse));

      await tester.tap(cards.first);
      await tester.pumpAndSettle();
      expect(barred().where((chosen) => chosen), hasLength(1));
    });

    testWidgets('a Board card is announced the same way', (tester) async {
      final semantics = tester.ensureSemantics();
      await _openIssues(tester);
      await tester.tap(_inIssues('Board'));
      await tester.pumpAndSettle();

      final card = find.ancestor(
        of: find.text('Notion import resumes after a crash'),
        matching: find.byType(Pressable),
      );
      expect(
        tester.getSemantics(card).label,
        startsWith('#10, Notion import resumes after a crash, open'),
      );
      semantics.dispose();
    });

    testWidgets('a row shows three labels and +N for the rest, and cuts a long one', (
      tester,
    ) async {
      final fake = FakeBackend();
      final long = 'a-label-as-long-as-a-sentence ' * 4;
      fake.github.list.insert(
        0,
        summaryOf(20, 'Many labels', labels: ['one', 'two', 'three', 'four', 'five', long]),
      );
      await _openIssues(tester, backend: fake);

      expect(find.text('three'), findsOneWidget);
      expect(find.text('four'), findsNothing);
      expect(find.text('+3'), findsOneWidget);
      expect(find.text('+1'), findsNothing);

      fake.github.list[0] = summaryOf(20, 'Many labels', labels: [long]);
      fake.github.list.insert(1, summaryOf(21, 'Another', labels: ['one']));
      shellWorkspace(tester).issuesOf('local').mirrorChanged();
      await tester.pumpAndSettle();
      final pill = find.ancestor(of: find.text(long), matching: find.byType(LabelPill));
      expect(tester.widget<Text>(find.text(long)).overflow, TextOverflow.ellipsis);
      expect(tester.getSize(pill).width, lessThanOrEqualTo(12 * 12));
      expect(tester.takeException(), isNull);
    });

    testWidgets('a status that can’t be changed says why', (tester) async {
      final fake = FakeBackend();
      fake.github.projectCanUpdate = false;
      await _openIssues(tester, backend: fake);
      await tester.tap(find.text('Ship the Issues board'));
      await tester.pumpAndSettle();

      expect(find.text('You can see this project but not change it.'), findsOneWidget);
      expect(find.byIcon(AppIcons.dropdown), findsNothing);
    });

    testWidgets('a status that can be changed shows no such line', (tester) async {
      await _openIssues(tester);
      await tester.tap(find.text('Ship the Issues board'));
      await tester.pumpAndSettle();

      expect(find.text('You can see this project but not change it.'), findsNothing);
      expect(find.byIcon(AppIcons.dropdown), findsOneWidget);
    });

    testWidgets('the pane holds grey bars while the issue reads', (tester) async {
      final fake = FakeBackend();
      final reading = Completer<void>();
      await _openIssues(tester, backend: fake);
      fake.github.holdIssue = reading.future;
      await tester.tap(find.text('Ship the Issues board'));
      await tester.pump();

      expect(find.byType(Skeleton), findsOneWidget);
      expect(find.text('Reading…'), findsNothing);

      reading.complete();
      await tester.pumpAndSettle();
      expect(find.byType(Skeleton), findsNothing);
      expect(find.text('Close issue'), findsOneWidget);
    });

    testWidgets('Create linked page opens a page titled as the issue', (tester) async {
      await _openIssues(tester);
      await tester.tap(find.text('Peers picker shows GitHub logins'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Create linked page'));
      await tester.pumpAndSettle();

      expect(find.text('Body of Peers picker shows GitHub logins.'), findsOneWidget);
    });

    testWidgets('New issue queues it and opens it beside the list', (tester) async {
      final fake = await _openIssues(tester);
      await tester.tap(find.text('New issue'));
      await tester.pumpAndSettle();
      final fields = find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField));
      await tester.enterText(fields.first, 'Week view hour grid');
      await tester.tap(find.text('Create issue'));
      await tester.pumpAndSettle();

      expect(fake.github.created.single, ('octo/notes', 'Week view hour grid', ''));
      expect(
        find.text('Queued “Week view hour grid”. It reaches GitHub the next time it syncs.'),
        findsOneWidget,
      );
      expect(find.byType(PendingMark), findsWidgets);
    });

    testWidgets('a refresh problem shows in words', (tester) async {
      final fake = FakeBackend();
      fake.github.problem = const GitHubProblem(kind: 'offline');
      await _openIssues(tester, backend: fake);
      expect(
        find.text('GitHub can’t be reached. Showing the issues as last refreshed.'),
        findsOneWidget,
      );
    });
  });

  group('Repository admin', () {
    testWidgets('opening it rebuilds the main area and the tab, not the sidebar', (tester) async {
      await _openIssues(tester);

      final counts = BuildCounts()..start();
      await tester.tap(_inIssues('Manage repository'));
      await tester.pumpAndSettle();
      counts.stop();

      expect(find.text('DEPLOY_KEY'), findsOneWidget);
      // Once as it opens, once with the admin settings read.
      expect(counts.of(AdminView), 2);
      // It opens in a new tab: the Issues tab goes quiet and the new one shows.
      expect(counts.of(TabFace), 2);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(IssuesView), 0);
    });

    testWidgets('deleting a secret asks first, naming it', (tester) async {
      final fake = await _openAdmin(tester);
      await tester.tap(find.text('Delete…').last);
      await tester.pumpAndSettle();
      expect(find.text('Delete the secret NPM_TOKEN?'), findsOneWidget);

      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(fake.repoAdmin.calls, isEmpty);

      await tester.tap(find.text('Delete…').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Delete secret'));
      await tester.pumpAndSettle();
      expect(fake.repoAdmin.calls, ['delete secret NPM_TOKEN']);
      expect(find.text('NPM_TOKEN'), findsNothing);
    });

    testWidgets('a new secret is sent from a masked field and cleared', (tester) async {
      final fake = await _openAdmin(tester);
      await tester.enterText(find.widgetWithText(TextField, 'DEPLOY_TOKEN'), 'API_KEY');
      final value = find.byWidgetPredicate((widget) => widget is TextField && widget.obscureText);
      await tester.enterText(value, 'hunter2');
      await tester.tap(find.text('Add secret'));
      await tester.pumpAndSettle();

      expect(fake.repoAdmin.calls, ['set secret API_KEY']);
      expect(tester.widget<TextField>(value).controller!.text, isEmpty);
      expect(find.text('hunter2'), findsNothing);
    });

    group('adding a secret whose name is in use', () {
      final name = find.widgetWithText(TextField, 'DEPLOY_TOKEN');
      final value = find.byWidgetPredicate((widget) => widget is TextField && widget.obscureText);

      testWidgets('asks before the old value goes, and Cancel keeps what was typed', (
        tester,
      ) async {
        final fake = await _openAdmin(tester);
        // GitHub stores it in capitals, so this is DEPLOY_KEY.
        await tester.enterText(name, 'deploy_key');
        await tester.enterText(value, 'hunter2');
        await tester.tap(find.text('Add secret'));
        await tester.pumpAndSettle();
        expect(find.text('Replace DEPLOY_KEY?'), findsOneWidget);
        expect(find.text('Its old value can’t be brought back.'), findsOneWidget);
        expect(fake.repoAdmin.calls, isEmpty);

        await tester.tap(find.text('Cancel'));
        await tester.pumpAndSettle();
        expect(fake.repoAdmin.calls, isEmpty);
        expect(tester.widget<TextField>(name).controller!.text, 'deploy_key');
        expect(tester.widget<TextField>(value).controller!.text, 'hunter2');

        await tester.tap(find.text('Add secret'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Replace'));
        await tester.pumpAndSettle();
        expect(fake.repoAdmin.calls, ['set secret deploy_key']);
        expect(tester.widget<TextField>(value).controller!.text, isEmpty);
      });

      testWidgets('Replace… on its row doesn’t ask a second time', (tester) async {
        final fake = await _openAdmin(tester);
        await tester.tap(find.text('Replace…').first);
        await tester.pumpAndSettle();
        await tester.enterText(value.last, 'hunter2');
        await tester.tap(find.text('Save secret'));
        await tester.pumpAndSettle();
        expect(fake.repoAdmin.calls, ['set secret DEPLOY_KEY']);
      });

      testWidgets('can’t be done before the names of the place chosen are read', (tester) async {
        final fake = await _openAdmin(tester);
        await tester.enterText(name, 'NPM_TOKEN');
        await tester.enterText(value, 'hunter2');

        final held = Completer<void>();
        fake.repoAdmin.secretsHeld = held.future;
        await tester.tap(find.text('Dependabot'));
        await tester.pump(const Duration(seconds: 1));
        // Actions' names aren't Dependabot's.
        expect(find.text('DEPLOY_KEY'), findsNothing);
        await tester.tap(find.text('Add secret'), warnIfMissed: false);
        await tester.pump(const Duration(seconds: 1));
        expect(fake.repoAdmin.calls, isEmpty);

        held.complete();
        await tester.pumpAndSettle();
        await tester.tap(find.text('Add secret'));
        await tester.pumpAndSettle();
        expect(find.text('Replace NPM_TOKEN?'), findsOneWidget);
      });
    });

    testWidgets('removing a collaborator asks first', (tester) async {
      final fake = await _openAdmin(tester);
      await tester.tap(find.text('Collaborators'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Remove…').last);
      await tester.pumpAndSettle();
      expect(find.text('Remove grace from octo/notes?'), findsOneWidget);
      await tester.tap(find.text('Remove').last);
      await tester.pumpAndSettle();
      expect(fake.repoAdmin.calls, ['remove grace']);
    });

    testWidgets('a ruleset unfolds its target and rules in words', (tester) async {
      await _openAdmin(tester);
      await tester.tap(find.text('Rulesets'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('View rules'));
      await tester.pumpAndSettle();

      Finder shown(String words) =>
          find.descendant(of: find.byType(RulesetDetail), matching: find.text(words));
      expect(shown('the default branch, release/*'), findsOneWidget);
      expect(shown('Block deletion'), findsOneWidget);
      expect(shown('Block force pushes'), findsOneWidget);
      expect(shown('Require a pull request before merging'), findsOneWidget);
      expect(shown('Required approving review count: 1'), findsOneWidget);
      expect(shown('Dismiss stale reviews on push: Yes'), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('^Rules of Protect main')), findsOneWidget);

      await tester.tap(find.text('Hide rules'));
      await tester.pumpAndSettle();
      expect(find.byType(RulesetDetail), findsNothing);
    });

    testWidgets('a tag ruleset reads "For tags", and a branch one "For branches"', (tester) async {
      final fake = FakeBackend()..repoAdmin.rulesetTarget = 'tag';
      await _openAdmin(tester, backend: fake);
      await tester.tap(find.text('Rulesets'));
      await tester.pumpAndSettle();
      expect(find.text('For tags'), findsOneWidget);
    });

    testWidgets('a branch ruleset reads "For branches"', (tester) async {
      await _openAdmin(tester);
      await tester.tap(find.text('Rulesets'));
      await tester.pumpAndSettle();
      expect(find.text('For branches'), findsOneWidget);
    });

    testWidgets('a rule setting with parts of its own is counted, not shown as JSON', (
      tester,
    ) async {
      final fake = FakeBackend();
      fake.repoAdmin.rulesetRules =
          '[{"type":"required_status_checks","parameters":{'
          '"strict_required_status_checks_policy":true,'
          '"required_status_checks":[{"context":"ci"}]}}]';
      await _openAdmin(tester, backend: fake);
      await tester.tap(find.text('Rulesets'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('View rules'));
      await tester.pumpAndSettle();

      Finder shown(String words) =>
          find.descendant(of: find.byType(RulesetDetail), matching: find.text(words));
      expect(shown('Require status checks to pass'), findsOneWidget);
      expect(shown('Strict required status checks policy: Yes'), findsOneWidget);
      expect(shown('Other settings: 1'), findsOneWidget);
      expect(find.textContaining('context'), findsNothing);
    });

    testWidgets('a run says what started it in words, and keeps a name it has none for', (
      tester,
    ) async {
      final fake = FakeBackend();
      fake.repoAdmin.runEvent = 'merge_group';
      await _openAdmin(tester, backend: fake);
      // The area's own name comes first; Secrets has an Actions choice of its own.
      await tester.tap(find.text('Actions').first);
      await tester.pumpAndSettle();
      expect(find.textContaining('After a push'), findsOneWidget);
      expect(find.textContaining('main, merge_group, '), findsOneWidget);

      fake.repoAdmin.runEvent = 'pull_request';
      await tester.tap(find.text('Secrets').first);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Actions').first);
      await tester.pumpAndSettle();
      expect(find.textContaining('main, For a change request, '), findsOneWidget);
    });

    testWidgets('removing someone is a red button', (tester) async {
      await _openAdmin(tester);
      await tester.tap(find.text('Collaborators'));
      await tester.pumpAndSettle();
      final remove = find.widgetWithText(LabelButton, 'Remove…');
      expect(remove, findsWidgets);
      for (final button in tester.widgetList<LabelButton>(remove)) {
        expect(button.tone, ButtonTone.destructive);
      }
    });

    testWidgets('on a phone the areas are a strip above the content, which has room to read', (
      tester,
    ) async {
      await pumpShell(tester, size: const Size(360, 800));
      shellWorkspace(tester).openAdmin('octo/notes');
      await tester.pumpAndSettle();

      final strip = find.byType(ChoiceStrip<AdminArea>);
      expect(strip, findsOneWidget);
      expect(
        tester.getTopLeft(find.byType(AreaColumn)).dy,
        greaterThan(tester.getBottomLeft(strip).dy),
      );
      expect(tester.getSize(find.byType(AreaColumn)).width, greaterThan(300));
      // Every area fits the phone, the strip scrolling to reach the last.
      for (final area in AdminArea.values) {
        final name = find.descendant(of: strip, matching: find.text(area.label));
        await tester.ensureVisible(name);
        await tester.tap(name);
        await tester.pumpAndSettle();
        // Stringified, so a failure shows where it overflowed.
        expect(
          '${tester.takeException() ?? ''}',
          isEmpty,
          reason: '${area.label} should fit a 360 px phone',
        );
      }
    });

    testWidgets('what follows an unfolded ruleset slides down from where it was', (tester) async {
      await _openAdmin(tester);
      await tester.tap(find.text('Rulesets'));
      await tester.pumpAndSettle();
      final below = find.text('Protect the default branch');
      final was = tester.getTopLeft(below).dy;

      await tester.tap(find.text('View rules'));
      await tester.pump();

      expect(tester.getTopLeft(below).dy, closeTo(was, 0.5));

      await tester.pumpAndSettle();

      expect(tester.getTopLeft(below).dy, greaterThan(was + 1));
    });

    testWidgets('a webhook lists its deliveries, each sent again on Redeliver', (tester) async {
      final fake = await _openAdmin(tester);
      await tester.tap(find.text('Webhooks'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Deliveries'));
      await tester.pumpAndSettle();

      expect(find.textContaining('Answered 500'), findsOneWidget);
      expect(find.textContaining('Answered 200'), findsOneWidget);
      await tester.tap(find.text('Redeliver').first);
      await tester.pumpAndSettle();
      expect(fake.repoAdmin.calls, ['redeliver 902 to hook 7']);
      expect(find.text('Sent the push delivery again.'), findsOneWidget);
    });

    testWidgets('making the repository public needs its name typed', (tester) async {
      final fake = await _openAdmin(tester);
      await tester.tap(find.text('Settings').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('private'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('public'));
      await tester.pumpAndSettle();
      expect(find.text('Make octo/notes public?'), findsOneWidget);

      await tester.tap(find.text('Make public'));
      await tester.pumpAndSettle();
      expect(fake.repoAdmin.calls, isEmpty);

      await tester.enterText(find.widgetWithText(TextField, 'octo/notes'), 'octo/notes');
      await tester.pump();
      await tester.tap(find.text('Make public'));
      await tester.pumpAndSettle();
      expect(fake.repoAdmin.calls, ['update public']);
    });

    testWidgets('on a locked phone it unlocks once the person is confirmed', (tester) async {
      final fake = FakeBackend();
      fake.repoAdmin.locked = true;
      await _openIssues(tester, backend: fake);
      shellWorkspace(tester).confirmPresence = () async => true;
      await tester.tap(_inIssues('Manage repository'));
      await tester.pumpAndSettle();
      expect(
        find.text('Unlock to manage repositories. It stays unlocked for 5 minutes.'),
        findsOneWidget,
      );

      await tester.tap(find.text('Unlock'));
      await tester.pumpAndSettle();
      expect(find.text('DEPLOY_KEY'), findsOneWidget);
    });

    testWidgets('a cancelled unlock stays locked and says why', (tester) async {
      final fake = FakeBackend();
      fake.repoAdmin.locked = true;
      await _openAdmin(tester, backend: fake);
      await tester.tap(find.text('Unlock'));
      await tester.pumpAndSettle();
      expect(find.text('Unlock was cancelled.'), findsOneWidget);
      expect(find.text('DEPLOY_KEY'), findsNothing);
    });

    testWidgets('a phone that can’t ask says what to do and stays locked', (tester) async {
      final fake = FakeBackend();
      fake.repoAdmin.locked = true;
      await _openIssues(tester, backend: fake);
      shellWorkspace(tester).confirmPresence = () async =>
          throw const PresenceUnavailable('Set a screen lock on this phone first.');
      await tester.tap(_inIssues('Manage repository'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Unlock'));
      await tester.pumpAndSettle();
      expect(find.text('Set a screen lock on this phone first.'), findsOneWidget);
      expect(find.text('DEPLOY_KEY'), findsNothing);
    });
  });
}
