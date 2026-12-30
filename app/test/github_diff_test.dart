// A pull request's Files changed tab (Phase D): the diff drawn by the line (hunks, signs, line
// numbers, note lines, folds, binary and too-large files), a lazy list that builds only what
// shows, line comments with their replies, a comment opened by a tap or a drag over numbers,
// and the review: comments waiting for Finish review go out as one, a single comment at once,
// and live buttons are off with the reason while GitHub can't be reached.
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/github_pulls.dart';
import 'package:cortexmd/src/state/diff_rows.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/layout.dart' show touchTarget;
import 'package:cortexmd/src/ui/github/diff_comments.dart';
import 'package:cortexmd/src/ui/github/diff_view.dart';
import 'package:cortexmd/src/ui/github/pull_files_tab.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/fake_github.dart';
import 'support/shell_harness.dart';

const _pull = 'octo/notes#12';

// The tab alone on a page, over the shell's workspace and fake GitHub.
Future<(FakeBackend, Workspace)> _openFiles(
  WidgetTester tester, {
  FakeBackend? backend,
  Size size = const Size(1200, 900),
}) async {
  final fake = await pumpShell(tester, backend: backend, size: size);
  final workspace = shellWorkspace(tester);
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Padding(
          padding: const EdgeInsets.all(16),
          child: PullFilesTab(workspace: workspace, pull: _pull, headSha: 'abc123'),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (fake, workspace);
}

// The line rows in order: week.dart's are context 10, del 11, add 11, add 12, context 12/13, note.
Finder _row(int at) => find.byType(DiffLineRow).at(at);

// A line number inside one row.
Finder _number(int row, String text) => find.descendant(of: _row(row), matching: find.text(text));

LineComment _comment(
  int id,
  String body, {
  int? line = 12,
  int? replyTo,
  bool outdated = false,
  String side = 'RIGHT',
}) => LineComment(
  id: id,
  path: 'lib/week.dart',
  line: line,
  side: side,
  inReplyTo: replyTo,
  author: replyTo == null ? 'ada' : 'grace',
  body: body,
  createdAt: '2026-12-13T09:00:00Z',
  outdated: outdated,
);

void main() {
  group('the diff', () {
    testWidgets('draws hunks, signs, line numbers and the note line', (tester) async {
      await _openFiles(tester);
      expect(find.text('lib/week.dart'), findsOneWidget);
      expect(find.text('+2'), findsOneWidget);
      expect(find.text('−1'), findsOneWidget);
      expect(find.text('@@ -10,3 +10,4 @@ class Week'), findsOneWidget);
      expect(find.text('final all = false;'), findsOneWidget);
      expect(find.text('final all = true;'), findsOneWidget);
      expect(find.text('No newline at end of file'), findsOneWidget);
      // A removed line has only an old number, an added one only a new one.
      expect(_number(1, '11'), findsOneWidget);
      expect(_number(2, '11'), findsOneWidget);
      expect(_number(4, '12'), findsOneWidget);
      expect(_number(4, '13'), findsOneWidget);
      expect(find.byType(DiffLineRow), findsNWidgets(6));
      // Signed as well as tinted, so colour is never the only cue.
      expect(find.text('+'), findsNWidgets(2));
      expect(find.text('−'), findsOneWidget);
    });

    testWidgets('says a binary file and a too-large one aren’t shown, and links to GitHub', (
      tester,
    ) async {
      final (fake, _) = await _openFiles(tester);
      expect(find.text('assets/logo.png'), findsOneWidget);
      expect(find.text('Binary file. It isn’t shown here.'), findsOneWidget);
      expect(find.text('This diff is too large to show here.'), findsOneWidget);
      expect(find.text('View on GitHub'), findsNWidgets(2));
      await tester.tap(find.text('View on GitHub').last);
      await tester.pumpAndSettle();
      expect(fake.openedLinks, ['https://github.com/octo/notes/pull/12/files#diff-generated']);
    });

    testWidgets('folds a file of 401 rows behind Load diff', (tester) async {
      final backend = FakeBackend();
      backend.github.pullFileList = [bigDiffFile('over.dart', 401)];
      await _openFiles(tester, backend: backend);
      expect(find.text('A large diff: 401 lines are folded.'), findsOneWidget);
      expect(find.text('context line 0'), findsNothing);

      await tester.tap(find.text('Load diff'));
      await tester.pumpAndSettle();
      expect(find.text('Load diff'), findsNothing);
      expect(find.text('context line 0'), findsOneWidget);
    });

    testWidgets('shows a file of 400 rows whole', (tester) async {
      final backend = FakeBackend();
      backend.github.pullFileList = [bigDiffFile('edge.dart', 400)];
      await _openFiles(tester, backend: backend);
      expect(find.text('Load diff'), findsNothing);
      expect(find.text('context line 0'), findsOneWidget);
    });

    testWidgets('builds only the rows on screen of a 5,000-line diff', (tester) async {
      final backend = FakeBackend();
      backend.github.pullFileList = [bigDiffFile('huge.dart', 5000)];
      await _openFiles(tester, backend: backend);
      await tester.tap(find.text('Load diff'));
      await tester.pumpAndSettle();
      expect(find.byType(DiffLineRow).evaluate().length, inInclusiveRange(10, 80));
      expect(find.text('added line 4998'), findsNothing);

      final list = find.descendant(of: find.byType(DiffView), matching: find.byType(Scrollable));
      final position = tester.state<ScrollableState>(list.first).position;
      // The list's length is an estimate until its rows are laid out, so go to the end twice.
      for (var jump = 0; jump < 3; jump++) {
        position.jumpTo(position.maxScrollExtent);
        await tester.pumpAndSettle();
      }
      expect(find.text('added line 4998'), findsOneWidget);
      expect(find.byType(DiffLineRow).evaluate().length, inInclusiveRange(10, 80));
    });
  });

  group('line comments', () {
    testWidgets('shows those on the pull request under their lines, with replies', (tester) async {
      final backend = FakeBackend();
      backend.github.lineCommentList = [
        _comment(7, 'Why seven?'),
        _comment(8, 'Magic number.', replyTo: 7),
        _comment(9, 'Old thought', line: null, outdated: true),
      ];
      await _openFiles(tester, backend: backend);
      expect(find.text('Why seven?'), findsOneWidget);
      expect(find.text('Magic number.'), findsOneWidget);
      expect(find.text('Old thought'), findsOneWidget);
      expect(find.text('Outdated'), findsOneWidget);
      // Under line 12 of the new side: after its row, before the next.
      final line = tester.getTopLeft(find.text('final grid = days * 24;')).dy;
      final thread = tester.getTopLeft(find.text('Why seven?')).dy;
      final next = tester.getTopLeft(find.text('return days;')).dy;
      expect(thread, inExclusiveRange(line, next));
    });

    testWidgets('a reply goes to GitHub and joins the thread', (tester) async {
      final backend = FakeBackend();
      backend.github.lineCommentList = [_comment(7, 'Why seven?')];
      await _openFiles(tester, backend: backend);
      await tester.tap(find.widgetWithText(LabelButton, 'Reply'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'Because a week.');
      await tester.pump();
      await tester.tap(find.widgetWithText(LabelButton, 'Reply').last);
      await tester.pumpAndSettle();
      expect(backend.github.replies, [(_pull, 7, 'Because a week.')]);
      expect(find.text('Because a week.'), findsOneWidget);
    });

    testWidgets('a tap on a line number opens a box under that line, on the right side', (
      tester,
    ) async {
      await _openFiles(tester);
      await tester.tap(_number(2, '11'));
      await tester.pumpAndSettle();
      expect(find.text('Comment on new line 11'), findsOneWidget);
      final line = tester.getTopLeft(find.text('final all = true;')).dy;
      final box = tester.getTopLeft(find.text('Comment on new line 11')).dy;
      final next = tester.getTopLeft(find.text('final grid = days * 24;')).dy;
      expect(box, inExclusiveRange(line, next));

      // The removed line's own number is the old side.
      await tester.tap(_number(1, '11'));
      await tester.pumpAndSettle();
      expect(find.text('Comment on old line 11'), findsOneWidget);
    });

    testWidgets('a line number is a 44 px hit area', (tester) async {
      await _openFiles(tester);
      final gutter = find.ancestor(of: _number(2, '11'), matching: find.byType(Container)).first;
      // A finger's width where the platform is touch (tests run as Android), 44 otherwise.
      expect(tester.getSize(gutter).width, touchTarget);
    });

    testWidgets('a drag over numbers takes a range', (tester) async {
      await _openFiles(tester);
      final from = tester.getCenter(_number(2, '11'));
      final to = tester.getCenter(_number(3, '12'));
      final mouse = await tester.startGesture(from, kind: PointerDeviceKind.mouse);
      await mouse.moveTo(from + const Offset(0, 4));
      await mouse.moveTo(to);
      await tester.pump();
      // The numbers being taken are filled with the selection's colour.
      final gutter = find.ancestor(of: _number(2, '11'), matching: find.byType(Container));
      expect(
        tester.widgetList<Container>(gutter).map((box) => box.color),
        contains(Palette.light.selected),
      );
      await mouse.up();
      await tester.pumpAndSettle();
      expect(find.text('Comment on new lines 11 to 12'), findsOneWidget);
    });

    testWidgets('opening a box rebuilds none of the line rows and slides the ones below', (
      tester,
    ) async {
      await _openFiles(tester);
      final below = find.text('return days;');
      final before = tester.getTopLeft(below).dy;
      final counts = BuildCounts()..start();
      await tester.tap(_number(2, '11'));
      // The frame the box opens: the rows below still show where they were.
      await tester.pump();
      expect(counts.of(DiffLineRow), 0);
      expect(tester.getTopLeft(below).dy, closeTo(before, 2));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(below).dy - before, greaterThan(150));
    });
  });

  group('the review', () {
    Future<void> comment(WidgetTester tester, Finder number, String words, String button) async {
      await tester.tap(number);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), words);
      await tester.pump();
      await tester.tap(find.widgetWithText(LabelButton, button));
      await tester.pumpAndSettle();
    }

    testWidgets('two pending comments go out as one review with both', (tester) async {
      final (fake, _) = await _openFiles(tester);
      await comment(tester, _number(2, '11'), 'Use a const.', 'Add to review');
      await comment(tester, _number(1, '11'), 'Why drop this?', 'Add to review');
      // Waiting, so nothing has gone out yet.
      expect(fake.github.reviews, isEmpty);
      expect(fake.github.singleComments, isEmpty);
      expect(find.text('Pending'), findsNWidgets(2));
      expect(find.text('2 pending comments'), findsOneWidget);

      await tester.tap(find.widgetWithText(LabelButton, 'Finish review'));
      await tester.pumpAndSettle();
      expect(find.text('2 line comments go with this review.'), findsOneWidget);
      await tester.tap(find.text('Request changes'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'Two things.');
      await tester.pump();
      await tester.tap(find.widgetWithText(LabelButton, 'Submit review'));
      await tester.pumpAndSettle();

      final reviews = fake.github.reviews;
      expect(reviews, hasLength(1));
      final (pull, event, body, comments) = reviews.single;
      expect(pull, _pull);
      expect(event, 'REQUEST_CHANGES');
      expect(body, 'Two things.');
      expect(
        [for (final each in comments) (each.path, each.line, each.side, each.body)],
        [
          ('lib/week.dart', 11, 'RIGHT', 'Use a const.'),
          ('lib/week.dart', 11, 'LEFT', 'Why drop this?'),
        ],
      );
      // They are comments on the pull request now, not waiting.
      expect(find.text('Pending'), findsNothing);
      expect(find.text('Use a const.'), findsOneWidget);
      expect(find.text('Why drop this?'), findsOneWidget);
    });

    testWidgets('a range goes out with its first line and side', (tester) async {
      final (fake, _) = await _openFiles(tester);
      final from = tester.getCenter(_number(2, '11'));
      final mouse = await tester.startGesture(from, kind: PointerDeviceKind.mouse);
      await mouse.moveTo(from + const Offset(0, 4));
      await mouse.moveTo(tester.getCenter(_number(3, '12')));
      await mouse.up();
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'Both lines.');
      await tester.pump();
      await tester.tap(find.widgetWithText(LabelButton, 'Add single comment'));
      await tester.pumpAndSettle();
      final (_, _, comment) = fake.github.singleComments.single;
      expect(
        (comment.line, comment.startLine, comment.side, comment.startSide),
        (12, 11, 'RIGHT', 'RIGHT'),
      );
    });

    testWidgets('Approve needs no words, and Comment with none waiting does', (tester) async {
      final (fake, _) = await _openFiles(tester);
      await tester.tap(find.widgetWithText(LabelButton, 'Finish review'));
      await tester.pumpAndSettle();
      expect(find.text('No line comments are waiting.'), findsOneWidget);
      expect(
        tester.widget<LabelButton>(find.widgetWithText(LabelButton, 'Submit review')).onPressed,
        isNull,
      );
      await tester.tap(find.text('Approve'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(LabelButton, 'Submit review'));
      await tester.pumpAndSettle();
      expect(fake.github.reviews.single.$2, 'APPROVE');
      expect(fake.github.reviews.single.$4, isEmpty);
    });

    testWidgets('a single comment goes to GitHub at once at the head the diff was read at', (
      tester,
    ) async {
      final (fake, _) = await _openFiles(tester);
      await comment(tester, _number(3, '12'), 'Just this.', 'Add single comment');
      final (pull, sha, sent) = fake.github.singleComments.single;
      expect(
        (pull, sha, sent.line, sent.side, sent.body),
        // The head as the diff was read, not as the page last knew it.
        (_pull, 'f00dfeed1234', 12, 'RIGHT', 'Just this.'),
      );
      expect(fake.github.reviews, isEmpty);
      expect(find.text('Just this.'), findsOneWidget);
      // The box closed and nothing waits.
      expect(find.text('Comment on new line 12'), findsNothing);
      expect(find.text('Pending'), findsNothing);
    });

    testWidgets('a pending comment can be taken back', (tester) async {
      await _openFiles(tester);
      await comment(tester, _number(2, '11'), 'Never mind.', 'Add to review');
      await tester.tap(
        find.descendant(of: find.byType(PendingCard), matching: find.byIcon(AppIcons.remove)),
      );
      await tester.pumpAndSettle();
      expect(find.text('Discard this comment?'), findsOneWidget);
      await tester.tap(find.widgetWithText(LabelButton, 'Discard'));
      await tester.pumpAndSettle();
      expect(find.text('Pending'), findsNothing);
      expect(find.text('Never mind.'), findsNothing);
    });

    testWidgets('GitHub’s own words are shown when it refuses', (tester) async {
      final (fake, _) = await _openFiles(tester);
      fake.github.writeFailures['lineComment'] = const BridgeError(
        code: 'POLICY_DENIED',
        message: 'This token can’t review pull requests. Give it Pull requests: Read and write.',
      );
      await comment(tester, _number(3, '12'), 'Nope.', 'Add single comment');
      expect(find.textContaining('Give it Pull requests: Read and write.'), findsOneWidget);
      expect(fake.github.singleComments, isEmpty);

      // The box stays, so the words aren't lost, and a retry goes through.
      await tester.tap(find.widgetWithText(LabelButton, 'Add single comment'));
      await tester.pumpAndSettle();
      expect(fake.github.singleComments, hasLength(1));
    });

    testWidgets('a moved head shows as a conflict in the sheet, and the review waits', (
      tester,
    ) async {
      final (fake, _) = await _openFiles(tester);
      await comment(tester, _number(2, '11'), 'Wait for it.', 'Add to review');
      fake.github.writeFailures['reviewPull'] = const BridgeError(
        code: 'CONFLICT',
        message: 'Head branch was modified. Review and try merging again.',
      );
      await tester.tap(find.widgetWithText(LabelButton, 'Finish review'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(LabelButton, 'Submit review'));
      await tester.pumpAndSettle();
      expect(find.text('Head branch was modified. Review and try merging again.'), findsOneWidget);
      expect(find.text('Submit review'), findsOneWidget);
      await tester.tap(find.widgetWithText(LabelButton, 'Cancel'));
      await tester.pumpAndSettle();
      expect(find.text('Pending'), findsOneWidget);
    });
  });

  group('offline', () {
    testWidgets('Finish review is off with the reason when the diff can’t be read', (tester) async {
      final backend = FakeBackend();
      backend.github.liveOffline = true;
      await _openFiles(tester, backend: backend);
      expect(find.text('GitHub can’t be reached.'), findsOneWidget);
      expect(find.text('Needs a connection'), findsOneWidget);
      expect(
        tester.widget<LabelButton>(find.widgetWithText(LabelButton, 'Finish review')).onPressed,
        isNull,
      );

      // Back online, Try again brings the diff and the button back.
      backend.github.liveOffline = false;
      await tester.tap(find.text('Try again'));
      await tester.pumpAndSettle();
      expect(find.text('lib/week.dart'), findsOneWidget);
      expect(find.text('Needs a connection'), findsNothing);
      expect(
        tester.widget<LabelButton>(find.widgetWithText(LabelButton, 'Finish review')).onPressed,
        isNotNull,
      );
    });

    testWidgets('losing the connection turns the live buttons off, and queuing stays on', (
      tester,
    ) async {
      final (fake, _) = await _openFiles(tester);
      await tester.tap(_number(2, '11'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'Offline thought.');
      await tester.pump();

      fake.github.liveOffline = true;
      await tester.tap(find.widgetWithText(LabelButton, 'Add single comment'));
      await tester.pumpAndSettle();
      expect(find.text('GitHub can’t be reached.'), findsOneWidget);

      // Now known to be off: the live button says why, and Finish review too.
      expect(
        tester
            .widget<LabelButton>(find.widgetWithText(LabelButton, 'Add single comment'))
            .onPressed,
        isNull,
      );
      expect(find.text('Needs a connection'), findsNWidgets(2));
      expect(
        tester.widget<LabelButton>(find.widgetWithText(LabelButton, 'Finish review')).onPressed,
        isNull,
      );
      // Adding to the review waits on this device, so it still works.
      expect(
        tester.widget<LabelButton>(find.widgetWithText(LabelButton, 'Add to review')).onPressed,
        isNotNull,
      );
      await tester.tap(find.widgetWithText(LabelButton, 'Add to review'));
      await tester.pumpAndSettle();
      expect(find.text('Pending'), findsOneWidget);
    });
  });

  group('the rows', () {
    test('a long file folds past 400 rows, and a comment is set in under its line', () {
      final files = [bigDiffFile('a.dart', 401), bigDiffFile('b.dart', 400)];
      final folded = diffItems(files, const {}, DiffNotes.none);
      expect(folded.whereType<FoldItem>().map((item) => item.file.path), ['a.dart']);
      // b: header, hunk header and 400 lines.
      expect(folded.whereType<LineItem>(), hasLength(400));

      final loaded = diffItems(files, {'a.dart'}, DiffNotes.none);
      expect(loaded.whereType<FoldItem>(), isEmpty);
      expect(loaded.whereType<LineItem>(), hasLength(801));

      const span = LineSpan('b.dart', 'RIGHT', 1, 1);
      final noted = diffItems(files, const {}, const DiffNotes(composer: span));
      final at = noted.indexWhere((item) => item is ComposerItem);
      expect(noted[at - 1], isA<LineItem>());
      expect((noted[at - 1] as LineItem).line.new_, 1);
    });
  });
}
