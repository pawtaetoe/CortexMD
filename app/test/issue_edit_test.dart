// Editing an issue's title, labels and assignees on its screen (docs/04 §3, Phase B of the
// space repositories plan): each edit sends only its own field, and a conflict names it.
import 'dart:async';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/github.dart';
import 'package:cortexmd/src/rust/api/people.dart';
import 'package:cortexmd/src/ui/github/issue_parts.dart';
import 'package:cortexmd/src/ui/github/issue_pickers.dart';
import 'package:cortexmd/src/ui/github/issue_title.dart';
import 'package:cortexmd/src/ui/github/pick_row.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _title = 'Ship the Issues board';

// Opens Issues, then the issue #9 beside the list.
Future<FakeBackend> _openIssue(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = await pumpShell(tester, backend: backend);
  shellWorkspace(tester).openIssues();
  await tester.pumpAndSettle();
  await tester.tap(find.text(_title));
  await tester.pumpAndSettle();
  return fake;
}

Finder _titleButton() =>
    find.descendant(of: find.byType(IssueTitle), matching: find.byType(Pressable));

Finder _titleField() =>
    find.descendant(of: find.byType(IssueTitle), matching: find.byType(TextField));

// The Labels or Assigned to row's button.
Finder _field(String name) => find.descendant(
  of: find.byWidgetPredicate((widget) => widget is IssueFieldRow && widget.name == name),
  matching: find.byType(Pressable),
);

Future<void> _rename(WidgetTester tester, String to) async {
  await tester.tap(_titleButton());
  await tester.pumpAndSettle();
  await tester.enterText(_titleField(), to);
}

// What each edit sent, by field: one left out of the map was left as it is.
List<Map<String, Object>> _sent(FakeBackend fake) => [
  for (final (_, edit) in fake.github.edits)
    {
      'title': ?edit.title,
      'state': ?edit.state,
      'labels': ?edit.labels,
      'assignees': ?edit.assignees,
    },
];

// The open picker's field for a username typed in.
Finder _typedLogin() =>
    find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField));

// A row of the open picker, found by what it picks.
Finder _pick(String text) => find.descendant(of: find.byType(PickRow), matching: find.text(text));

void main() {
  group('Title', () {
    testWidgets('Enter saves the new title, and only the title', (tester) async {
      final fake = await _openIssue(tester);
      await _rename(tester, '  Ship the Issues board, edited ');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();

      expect(fake.github.edits.single.$1, 'octo/notes#9');
      expect(_sent(fake), [
        {'title': 'Ship the Issues board, edited'},
      ]);
      expect(find.text('Renaming #9. It reaches GitHub the next time it syncs.'), findsOneWidget);
      expect(_titleField(), findsNothing);
    });

    testWidgets('the text being renamed stands clear of the field\'s edge', (tester) async {
      await _openIssue(tester);
      await tester.tap(_titleButton());
      await tester.pumpAndSettle();

      final text = find.descendant(of: _titleField(), matching: find.byType(EditableText));
      final field = tester.getRect(_titleField());
      // The edge is drawn inside the field, under 5 px in.
      expect(tester.getRect(text).left - field.left, greaterThanOrEqualTo(Space.sm));
      expect(field.right - tester.getRect(text).right, greaterThanOrEqualTo(Space.sm));
      expect(field.bottom - tester.getRect(text).bottom, greaterThanOrEqualTo(Space.sm));
    });

    testWidgets('clicking away saves it too', (tester) async {
      final fake = await _openIssue(tester);
      await _rename(tester, 'Ship it');
      await tester.tapAt(const Offset(700, 700));
      await tester.pumpAndSettle();

      expect(_sent(fake), [
        {'title': 'Ship it'},
      ]);
    });

    testWidgets('Escape keeps the old title and sends nothing', (tester) async {
      final fake = await _openIssue(tester);
      await _rename(tester, 'Something else');
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();

      expect(fake.github.edits, isEmpty);
      expect(_titleField(), findsNothing);
      expect(
        find.descendant(of: find.byType(IssueTitle), matching: find.text(_title)),
        findsOneWidget,
      );
    });

    testWidgets('an empty title is refused in words and nothing is sent', (tester) async {
      final fake = await _openIssue(tester);
      await _rename(tester, '   ');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();

      expect(find.textContaining('A title can’t be empty'), findsOneWidget);
      // Still editing, so it can be fixed.
      expect(_titleField(), findsOneWidget);
      expect(fake.github.edits, isEmpty);

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(fake.github.edits, isEmpty);
    });

    testWidgets('the same title sends nothing', (tester) async {
      final fake = await _openIssue(tester);
      await _rename(tester, _title);
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();

      expect(fake.github.edits, isEmpty);
    });
  });

  group('while a picker loads', () {
    for (final (field, label, choice) in [
      ('Labels', 'Loading labels', 'import'),
      ('Assigned to', 'Loading people', '@ada'),
    ]) {
      testWidgets('$field shows a spinner a screen reader names, then the choices', (tester) async {
        final fake = await _openIssue(tester);
        final gate = fake.github.pickerGate = Completer<void>();
        await tester.tap(_field(field));
        // The spinner turns until the gate opens, so the frames are pumped by hand.
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 300));

        expect(find.bySemanticsLabel(label), findsOneWidget);
        expect(find.byType(PickRow), findsNothing);

        gate.complete();
        await tester.pumpAndSettle();
        expect(find.bySemanticsLabel(label), findsNothing);
        expect(_pick(choice), findsOneWidget);
      });
    }
  });

  group('Labels', () {
    testWidgets('the picker lists the repository’s labels, ticking the issue’s own', (
      tester,
    ) async {
      await _openIssue(tester);
      await tester.tap(_field('Labels'));
      await tester.pumpAndSettle();

      final rows = find.byType(PickRow);
      expect(rows, findsNWidgets(3));
      for (final name in ['bug', 'import', 'ui']) {
        expect(find.descendant(of: rows, matching: find.widgetWithText(LabelPill, name)), findsOne);
        expect(_pick(name), findsOneWidget);
      }
      expect(find.byIcon(AppIcons.picked), findsOneWidget);
    });

    testWidgets('changing them sends only the labels, as chosen', (tester) async {
      final fake = await _openIssue(tester);
      await tester.tap(_field('Labels'));
      await tester.pumpAndSettle();
      await tester.tap(_pick('bug'));
      await tester.tap(_pick('ui'));
      await tester.pump();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      expect(_sent(fake), [
        {
          'labels': ['bug'],
        },
      ]);
      expect(
        find.text('Changing the labels on #9. It reaches GitHub the next time it syncs.'),
        findsOneWidget,
      );
    });

    testWidgets('saving them as they were sends nothing', (tester) async {
      final fake = await _openIssue(tester);
      await tester.tap(_field('Labels'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      expect(fake.github.edits, isEmpty);
    });

    testWidgets('a label the mirror doesn’t list stays pickable, so it can be removed', (
      tester,
    ) async {
      final fake = FakeBackend();
      fake.github.repoLabels = const [IssueLabel(name: 'bug', color: 'd73a4a')];
      await _openIssue(tester, backend: fake);
      await tester.tap(_field('Labels'));
      await tester.pumpAndSettle();

      expect(find.byType(PickRow), findsNWidgets(2));
      await tester.tap(_pick('ui'));
      await tester.pump();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(_sent(fake), [
        {'labels': <String>[]},
      ]);
    });
  });

  group('Assignees', () {
    FakeBackend withPeers() {
      final fake = FakeBackend();
      fake.people.peerList.addAll(const [
        Peer(id: 'p2', name: 'No Login', email: 'nologin@example.com'),
        Peer(id: 'p3', name: 'Alan Turing', email: 'alan@example.com', githubLogin: 'alan'),
      ]);
      return fake;
    }

    testWidgets('Peers with a GitHub username come first, then logins seen on the repository', (
      tester,
    ) async {
      await _openIssue(tester, backend: withPeers());
      await tester.tap(_field('Assigned to'));
      await tester.pumpAndSettle();

      expect(_pick('No Login'), findsNothing);
      // Peers in their order, then the others: `alan` is a Peer, so it is listed once.
      final order = ['Grace Hopper', 'Alan Turing', '@ada'];
      final tops = [for (final text in order) tester.getTopLeft(_pick(text)).dy];
      expect(tops, [...tops]..sort());
      expect(_pick('@grace-h'), findsOneWidget);
      expect(_pick('@alan'), findsOneWidget);
      expect(_pick('@ada'), findsOneWidget);
      expect(find.byType(PickRow), findsNWidgets(3));
    });

    testWidgets('picking a Peer sends only the assignees, by login', (tester) async {
      final fake = await _openIssue(tester, backend: withPeers());
      await tester.tap(_field('Assigned to'));
      await tester.pumpAndSettle();
      await tester.tap(_pick('Grace Hopper'));
      await tester.tap(_pick('@ada'));
      await tester.pump();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      expect(_sent(fake), [
        {
          'assignees': ['grace-h', 'ada'],
        },
      ]);
      expect(
        find.text('Changing who #9 is assigned to. It reaches GitHub the next time it syncs.'),
        findsOneWidget,
      );
    });

    testWidgets('a typed username is added, with its @ dropped', (tester) async {
      final fake = await _openIssue(tester);
      await tester.tap(_field('Assigned to'));
      await tester.pumpAndSettle();
      await tester.enterText(_typedLogin(), '@Linus-T');
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      expect(_sent(fake), [
        {
          'assignees': ['Linus-T'],
        },
      ]);
    });

    testWidgets('something that isn’t a username is refused in words', (tester) async {
      final fake = await _openIssue(tester);
      await tester.tap(_field('Assigned to'));
      await tester.pumpAndSettle();
      await tester.enterText(_typedLogin(), 'not a login!');
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      expect(find.textContaining('doesn’t look like a GitHub username'), findsOneWidget);
      expect(fake.github.edits, isEmpty);
    });

    testWidgets('people that can’t be read are said so, and a typed username still works', (
      tester,
    ) async {
      final fake = withPeers();
      fake.github.seenAssignees = const [];
      final opened = await _openIssue(tester, backend: fake);
      fake.people.peersFailure = const BridgeError(
        code: 'SERVER_OFFLINE',
        message: 'The server can’t be reached.',
      );
      await tester.tap(_field('Assigned to'));
      await tester.pumpAndSettle();

      expect(
        find.text(
          'Couldn’t read the people on this repository. '
          'You can still type a GitHub username below.',
        ),
        findsOneWidget,
      );
      await tester.enterText(_typedLogin(), 'ada');
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(_sent(opened), [
        {
          'assignees': ['ada'],
        },
      ]);
    });

    testWidgets('the picker says nothing of failure when everyone was read', (tester) async {
      await _openIssue(tester, backend: withPeers());
      await tester.tap(_field('Assigned to'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Couldn’t read the people'), findsNothing);
    });

    testWidgets('clearing everyone sends an empty list', (tester) async {
      final fake = FakeBackend();
      // #12 has `ada` assigned.
      await pumpShell(tester, backend: fake);
      shellWorkspace(tester).openIssues();
      await tester.pumpAndSettle();
      await tester.tap(find.text('Calendar week view drops all-day events'));
      await tester.pumpAndSettle();
      await tester.tap(_field('Assigned to'));
      await tester.pumpAndSettle();
      await tester.tap(_pick('@ada'));
      await tester.pump();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      expect(_sent(fake), [
        {'assignees': <String>[]},
      ]);
    });
  });

  group('Conflicts', () {
    for (final (field, mine, theirs) in [
      ('title', 'Ship it', 'Ship the board'),
      ('labels', 'bug, ui', 'ui'),
      ('assignees', 'ada', 'none'),
    ]) {
      testWidgets('a conflict on the $field names it with both sides', (tester) async {
        final fake = FakeBackend();
        fake.github.changes = [
          QueuedChange(
            opId: 'op-1',
            kind: 'edit_issue',
            status: 'conflict',
            conflicts: [ChangeConflict(field: field, mine: mine, theirs: theirs)],
          ),
        ];
        await _openIssue(tester, backend: fake);

        expect(
          find.text(
            'GitHub changed the $field while your edit waited. Yours: $mine. GitHub’s: $theirs.',
          ),
          findsOneWidget,
        );
        await tester.tap(find.text('Keep GitHub’s'));
        await tester.pumpAndSettle();
        expect(fake.github.resolved, [('op-1', false)]);
      });
    }

    testWidgets('an edit that waits shows as a queued change', (tester) async {
      final fake = FakeBackend();
      fake.github.changes = const [
        QueuedChange(opId: 'op-2', kind: 'edit_issue', status: 'pending', conflicts: []),
      ];
      await _openIssue(tester, backend: fake);

      expect(find.text('1 change is waiting to send to GitHub.'), findsOneWidget);
    });
  });
}
