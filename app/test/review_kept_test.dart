// Unsent review words kept on the device: they come back after the app ends, for their account
// and pull request only, stay on their own line or are shown apart, go once GitHub has them or
// they are discarded, and are never sent twice or on their own.
import 'dart:async';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/github_pulls.dart';
import 'package:cortexmd/src/state/diff_rows.dart';
import 'package:cortexmd/src/state/review_keeper.dart';
import 'package:cortexmd/src/state/review_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/close_guard.dart';
import 'package:cortexmd/src/ui/github/diff_comments.dart';
import 'package:cortexmd/src/ui/github/diff_view.dart';
import 'package:cortexmd/src/ui/github/lock_parts.dart';
import 'package:cortexmd/src/ui/github/pull_files_tab.dart';
import 'package:cortexmd/src/ui/github/review_bar.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/settings/github_settings.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/fake_github.dart';
import 'support/shell_harness.dart';

const _pull = 'octo/notes#12';
const _key = ('ada', _pull);
const _path = 'lib/week.dart';
const _offline = BridgeError(code: 'SERVER_OFFLINE', message: 'GitHub can’t be reached.');
const _refused = BridgeError(code: 'CONFLICT', message: 'Head branch was modified.');

// The Files changed tab over a fresh app, with what the device kept as `kept`.
Future<(FakeBackend, Workspace)> _open(
  WidgetTester tester, {
  Map<(String, String), Map<String, ReviewNote>>? kept,
  String? account = 'ada',
  String pull = _pull,
  String head = 'abc123',
  void Function(FakeBackend fake)? prepare,
}) async {
  final fake = FakeBackend();
  fake.github
    ..account = account
    ..moveHead(head);
  if (kept != null) fake.github.kept = kept;
  prepare?.call(fake);
  await pumpShell(tester, backend: fake, size: const Size(1200, 900));
  final workspace = shellWorkspace(tester);
  await _show(tester, workspace, pull: pull);
  return (fake, workspace);
}

// The tab as the page builds it once it read `head`.
Future<void> _show(
  WidgetTester tester,
  Workspace workspace, {
  String pull = _pull,
  String head = 'abc123',
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: PullFilesTab(workspace: workspace, pull: pull, headSha: head),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

// A push that changes new line 11 of the file.
void _push(FakeBackend fake, [String sha = 'def456']) {
  fake.github
    ..moveHead(sha)
    ..pullFileList = [
      diffFileOf(_path, [
        (kind: 'context', old: 10, new_: 10, text: 'final days = 7;'),
        (kind: 'del', old: 11, new_: null, text: 'final all = false;'),
        (kind: 'add', old: null, new_: 11, text: 'final all = maybe;'),
        (kind: 'add', old: null, new_: 12, text: 'final grid = days * 24;'),
        (kind: 'context', old: 12, new_: 13, text: 'return days;'),
      ]),
    ];
}

// Presses while something spins, which never settles.
Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder, warnIfMissed: false);
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
}

// The app gone without a word, as in a crash; what was written by then is all there is.
Future<Map<(String, String), Map<String, ReviewNote>>> _crash(
  WidgetTester tester,
  FakeBackend fake,
) async {
  final left = {
    for (final MapEntry(:key, :value) in fake.github.kept.entries) key: {...value},
  };
  await tester.pumpWidget(const SizedBox());
  await tester.pumpAndSettle();
  return left;
}

ReviewNote _note(
  String id, {
  String kind = 'pending',
  String code = 'final all = true;',
  String around =
      '-1 final days = 7;\n0 final all = true;\n1 final grid = days * 24;\n2 return days;',
  int line = 11,
  int? to,
}) => ReviewNote(
  around: around,
  id: id,
  kind: kind,
  path: _path,
  side: 'RIGHT',
  fromLine: line,
  toLine: line,
  code: code,
  replyTo: to,
  body: 'Words of $id.',
);

Map<(String, String), Map<String, ReviewNote>> _device(List<ReviewNote> notes) => {
  _key: {for (final note in notes) note.id: note},
};

Finder _number(int row, String text) =>
    find.descendant(of: find.byType(DiffLineRow).at(row), matching: find.text(text));

Finder _button(String label) => find.widgetWithText(LabelButton, label);

Future<void> _press(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Future<void> _type(WidgetTester tester, String words) async {
  await tester.enterText(find.byType(TextField).last, words);
  await tester.pump(const Duration(milliseconds: 500));
  await tester.pumpAndSettle();
}

Future<void> _submit(WidgetTester tester) async {
  await _press(tester, _button('Finish review'));
  await _press(tester, _button('Submit review'));
}

ReviewState _review(Workspace workspace) => workspace.reviewOf(_pull, 'abc123')..views -= 1;

void main() {
  testWidgets('pending, typed and summary words come back after a crash, unsent', (tester) async {
    final (fake, _) = await _open(tester);
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Pending words.');
    await _press(tester, _button('Add to review'));
    await _press(tester, _number(3, '12'));
    await _type(tester, 'Half a tho');
    await _press(tester, _button('Finish review'));
    await _type(tester, 'My summary.');
    final kept = await _crash(tester, fake);

    final (again, _) = await _open(tester, kept: kept);
    expect(find.text('2 unsent comments and a summary came back.'), findsOneWidget);
    expect(find.text('Pending words.'), findsOneWidget);
    expect(find.text('Half a tho'), findsOneWidget);
    await _press(tester, _button('Finish review'));
    expect(find.text('My summary.'), findsOneWidget);
    expect(again.github.reviews, isEmpty);
    expect(again.github.singleComments, isEmpty);
  });

  testWidgets('typing is written once a pause', (tester) async {
    final (fake, _) = await _open(tester);
    await _press(tester, _number(2, '11'));
    await tester.enterText(find.byType(TextField), 'W');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.enterText(find.byType(TextField), 'Words');
    await tester.pump(const Duration(milliseconds: 300));
    expect(fake.github.kept[_key] ?? {}, isEmpty);
    await tester.pump(const Duration(milliseconds: 150));
    expect(fake.github.kept[_key]!.values.single.body, 'Words');
  });

  testWidgets('another account or pull request shows none of them', (tester) async {
    final kept = _device([_note('a1')]);
    await _open(tester, kept: kept, account: 'grace');
    expect(find.text('Words of a1.'), findsNothing);
    await _open(tester, kept: kept, pull: 'octo/notes#13');
    expect(find.text('Words of a1.'), findsNothing);
    expect(kept[_key], hasLength(1));
  });

  testWidgets('a changed account takes the words off the screen', (tester) async {
    final (fake, workspace) = await _open(tester, kept: _device([_note('a1')]));
    expect(find.text('Words of a1.'), findsOneWidget);
    fake.github.account = null;
    await workspace.githubSettingsChanged();
    await tester.pumpAndSettle();
    expect(find.text('Words of a1.'), findsNothing);
    expect(find.textContaining('came back'), findsNothing);
    // The notice goes.
    await tester.pump(const Duration(seconds: 10));
  });

  testWidgets('an accepted review deletes its notes, even when reading after it fails', (
    tester,
  ) async {
    final (fake, workspace) = await _open(
      tester,
      kept: _device([_note('a1'), _note('s1', kind: 'summary')]),
    );
    fake.github.commentsFailure = _offline;
    await _submit(tester);
    expect(find.text('Finish your review'), findsNothing);
    expect(fake.github.reviews.single.$3, 'Words of s1.');
    expect(fake.github.reviews.single.$4.single.body, 'Words of a1.');
    expect(fake.github.reviewShas, ['abc123']);
    expect(fake.github.kept[_key], isEmpty);
    expect(_review(workspace).holdsWords, isFalse);
    expect(find.textContaining('came back'), findsNothing);
  });

  testWidgets('a refused review keeps its notes and may be sent again', (tester) async {
    final (fake, _) = await _open(tester, kept: _device([_note('a1')]));
    fake.github.writeFailures['reviewPull'] = _refused;
    await _submit(tester);
    expect(fake.github.kept[_key]!.keys, ['a1']);
    expect(find.textContaining('may already be on GitHub'), findsNothing);
    await _press(tester, _button('Submit review'));
    expect(fake.github.reviews, hasLength(1));
    expect(fake.github.kept[_key], isEmpty);
  });

  testWidgets('no answer keeps the notes, says so, and nothing sends again by itself', (
    tester,
  ) async {
    final (fake, _) = await _open(tester, kept: _device([_note('a1')]));
    fake.github.writeFailures['reviewPull'] = _offline;
    await _submit(tester);
    expect(find.textContaining('may already be on GitHub'), findsNWidgets(2));
    expect(fake.github.reviews, isEmpty);
    await _press(tester, _button('Cancel'));
    expect(find.textContaining('may already be on GitHub'), findsOneWidget);

    final (again, _) = await _open(tester, kept: await _crash(tester, fake));
    expect(find.text('Words of a1.'), findsOneWidget);
    expect(find.textContaining('may already be on GitHub'), findsOneWidget);
    expect(again.github.reviews, isEmpty);
  });

  testWidgets('a comment whose line changed is shown apart and not sent', (tester) async {
    final (fake, _) = await _open(
      tester,
      kept: _device([
        _note('a1'),
        _note('b1', code: 'final all = maybe;', around: '0 final all = maybe;'),
        _note('c1', kind: 'typing', line: 40),
        _note('d1', kind: 'reply', to: 77),
      ]),
    );
    expect(find.byType(UnplacedCard), findsNWidgets(3));
    expect(find.byType(PendingCard), findsOneWidget);
    expect(find.text('final all = maybe;'), findsOneWidget);
    await _submit(tester);
    expect(fake.github.reviews.single.$4.single.body, 'Words of a1.');
    expect(fake.github.kept[_key]!.keys, ['b1', 'c1', 'd1']);

    await _press(tester, _button('Discard').at(1));
    await _press(tester, _button('Cancel').last);
    expect(find.byType(UnplacedCard), findsNWidgets(3));
    await _press(tester, _button('Discard').at(1));
    await _press(tester, _button('Discard').last);
    expect(find.byType(UnplacedCard), findsNWidgets(2));
    await tester.pump(const Duration(milliseconds: 500));
    expect(fake.github.kept[_key], hasLength(2));
  });

  testWidgets('Discard asks, then deletes all of them', (tester) async {
    final kept = _device([_note('a1'), _note('b1', kind: 'typing'), _note('s1', kind: 'summary')]);
    final (fake, _) = await _open(tester, kept: kept);
    await _press(tester, _button('Discard'));
    await _press(tester, _button('Cancel').last);
    expect(fake.github.kept[_key], hasLength(3));
    await _press(tester, _button('Discard'));
    await _press(tester, _button('Discard').last);
    expect(fake.github.kept[_key], isEmpty);
    expect(find.textContaining('came back'), findsNothing);
    expect(find.byType(PendingCard), findsNothing);
    expect(find.byType(ComposerCard), findsNothing);
  });

  testWidgets('two windows keep each other’s comments', (tester) async {
    final (fake, _) = await _open(tester);
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Mine.');
    fake.github.kept[_key]!['b1'] = _note('b1');
    await _type(tester, 'Mine, longer.');
    await _press(tester, _button('Cancel'));
    await _press(tester, _button('Discard'));
    await tester.pump(const Duration(milliseconds: 500));
    expect(fake.github.kept[_key]!.keys, ['b1']);
  });

  testWidgets('closing Finish review asks nothing and keeps the summary', (tester) async {
    await _open(tester);
    await _press(tester, _button('Finish review'));
    await _type(tester, 'My summary.');
    await _press(tester, _button('Cancel'));
    expect(find.text('Discard what you typed?'), findsNothing);
    expect(find.text('Finish your review'), findsNothing);
    await _press(tester, _button('Finish review'));
    expect(find.text('My summary.'), findsOneWidget);
  });

  testWidgets('Cancel and another line ask before the open box’s words go', (tester) async {
    await _open(tester);
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Words.');
    for (final leave in [_button('Cancel'), _number(3, '12')]) {
      await _press(tester, leave);
      expect(find.text('Discard what you typed?'), findsOneWidget);
      await _press(tester, _button('Keep editing'));
      expect(find.text('Words.'), findsOneWidget);
    }
    await _press(tester, _number(3, '12'));
    await _press(tester, _button('Discard'));
    expect(find.text('Words.'), findsNothing);
    expect(find.text('Comment on new line 12'), findsOneWidget);
  });

  testWidgets('a device that can’t keep them says so, and closing the app asks', (tester) async {
    final (fake, workspace) = await _open(tester);
    fake.github.keepFails = true;
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Words.');
    expect(find.textContaining('Couldn’t keep your unsent review'), findsOneWidget);
    final context = tester.element(find.byType(PullFilesTab));
    var closes = mayClose(context, workspace);
    await tester.pumpAndSettle();
    expect(find.textContaining('Your unsent review of $_pull'), findsOneWidget);
    await _press(tester, _button('Cancel').last);
    expect(await closes, isFalse);

    fake.github.keepFails = false;
    closes = mayClose(context, workspace);
    await tester.pumpAndSettle();
    expect(await closes, isTrue);
    expect(fake.github.kept[_key], hasLength(1));
  });

  testWidgets('a review on its way can’t be sent again, and says it is being sent', (tester) async {
    final (fake, _) = await _open(tester, kept: _device([_note('a1')]));
    final gate = fake.github.changeGate = Completer<void>();
    await _press(tester, _button('Finish review'));
    await _tap(tester, _button('Submit review'));
    await _tap(tester, _button('Cancel'));
    expect(find.text('Sending your review'), findsOneWidget);
    await _tap(tester, _button('Finish review'));
    if (_button('Submit review').evaluate().isNotEmpty) {
      await _tap(tester, _button('Submit review'));
    }
    gate.complete();
    await tester.pumpAndSettle();
    expect(fake.github.reviews, hasLength(1));
    expect(find.text('Sending your review'), findsNothing);
  });

  testWidgets('an approval on its way outlives the closed tab', (tester) async {
    final (fake, workspace) = await _open(tester);
    final gate = fake.github.changeGate = Completer<void>();
    await _press(tester, _button('Finish review'));
    await _press(tester, find.text('Approve'));
    await _tap(tester, _button('Submit review'));
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: PullFilesTab(workspace: workspace, pull: _pull, headSha: 'abc123'),
        ),
      ),
    );
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Sending your review'), findsOneWidget);
    gate.complete();
    await tester.pumpAndSettle();
    expect(fake.github.reviews, hasLength(1));
  });

  testWidgets('a review names the commit whose diff was read', (tester) async {
    var pushes = 0;
    final (fake, _) = await _open(
      tester,
      kept: _device([_note('a1')]),
      prepare: (fake) => fake.github.duringFileRead = () {
        if (pushes++ == 0) _push(fake);
      },
    );
    expect(find.text('final all = maybe;'), findsOneWidget);
    expect(find.byType(UnplacedCard), findsOneWidget);
    await _press(tester, _button('Finish review'));
    await _type(tester, 'My summary.');
    await _press(tester, _button('Submit review'));
    expect(fake.github.reviewShas, ['def456']);
    expect(fake.github.reviews.single.$4, isEmpty);
  });

  testWidgets('words typed before the account is known are kept under it', (tester) async {
    final (fake, workspace) = await _open(tester, account: null);
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Pending words.');
    await _press(tester, _button('Add to review'));
    await _press(tester, _number(3, '12'));
    await _type(tester, 'Half a tho');
    expect(find.textContaining('Couldn’t keep your unsent review'), findsOneWidget);
    fake.github.account = 'ada';
    fake.github.kept[_key] = {'k1': _note('k1')};
    await workspace.githubSettingsChanged();
    await tester.pumpAndSettle();
    for (final words in ['Pending words.', 'Half a tho', 'Words of k1.']) {
      expect(find.text(words), findsOneWidget, reason: words);
    }
    expect(fake.github.kept[_key], hasLength(3));
    expect(find.textContaining('Couldn’t keep your unsent review'), findsNothing);
  });

  test('what couldn’t be written is never kept under the next account', () async {
    final github = FakeBackend().github;
    final keeper = ReviewKeeper(github, _pull);
    await keeper.read();
    final gate = github.keepGate = Completer<void>();
    keeper
      ..put(_note('a1'))
      ..put(_note('a2'));
    final writing = keeper.flush();
    await pumpEventQueue();
    github.account = 'grace';
    await keeper.read();
    gate.complete();
    await writing;
    await keeper.flush();
    expect(github.kept[('grace', _pull)] ?? {}, isEmpty);
  });

  testWidgets('another send leaves "may already be on GitHub" of the review', (tester) async {
    final (fake, workspace) = await _open(tester, kept: _device([_note('a1')]));
    fake.github.writeFailures['reviewPull'] = _offline;
    await _submit(tester);
    await _press(tester, _button('Cancel'));
    await _review(workspace).check();
    await tester.pumpAndSettle();
    await _press(tester, _number(3, '12'));
    await _type(tester, 'Single.');
    await _press(tester, _button('Add single comment'));
    expect(fake.github.singleComments, hasLength(1));
    expect(find.textContaining('may already be on GitHub'), findsOneWidget);
    expect(fake.github.kept[_key], hasLength(2));

    await _submit(tester);
    expect(find.textContaining('may already be on GitHub'), findsNothing);
    expect(fake.github.kept[_key], isEmpty);
  });

  testWidgets('discarding a comment that may have been sent takes its warning along', (
    tester,
  ) async {
    final (fake, _) = await _open(tester);
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Single.');
    fake.github.writeFailures['lineComment'] = _offline;
    await _press(tester, _button('Add single comment'));
    expect(find.textContaining('may already be on GitHub'), findsOneWidget);
    await _press(tester, _button('Cancel'));
    await _press(tester, _button('Discard').last);
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.textContaining('may already be on GitHub'), findsNothing);
    expect(fake.github.kept[_key], isEmpty);
  });

  testWidgets('a token saved is taken up even when reading after it fails', (tester) async {
    final (fake, workspace) = await _open(tester, kept: _device([_note('a1')]));
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Column(
            children: [
              Expanded(
                child: PullFilesTab(workspace: workspace, pull: _pull, headSha: 'abc123'),
              ),
              Expanded(
                child: SingleChildScrollView(child: GitHubSettingsSection(workspace: workspace)),
              ),
            ],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    fake.github
      ..account = 'grace'
      ..settingsFailure = _refused;
    await tester.enterText(find.byType(TextField).first, 'ghp_new');
    await _press(tester, find.textContaining(RegExp('^(Save|Replace) token')).first);
    expect(find.text('Words of a1.'), findsNothing);
    expect([
      for (final notice in workspace.notices.shown.value) notice.words,
    ], contains('Your unsent review comments are kept on this device for ada.'));
    expect(fake.github.kept[_key], hasLength(1));
    // The notices go.
    await tester.pump(const Duration(seconds: 10));
  });

  testWidgets('changing the token asks when words couldn’t be kept', (tester) async {
    final (fake, workspace) = await _open(tester);
    fake.github.keepFails = true;
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Words.');
    expect(await workspace.keepReviews(), [_pull]);
    // Gone, as the user was asked, and the notice doesn't claim otherwise.
    fake.github.changeToken('grace');
    await workspace.githubSettingsChanged();
    await tester.pumpAndSettle();
    expect(find.text('Words.'), findsNothing);
    final notices = [for (final notice in workspace.notices.shown.value) notice.words];
    expect(notices, contains(contains('couldn’t be kept on this device, and are gone')));
    expect(notices, isNot(contains(contains('are kept on this device'))));
    await tester.pump(const Duration(seconds: 10));
  });

  testWidgets('words go out only with the token they were written under', (tester) async {
    final (fake, workspace) = await _open(tester, kept: _device([_note('a1')]));
    // Settings saved another token, and the window hasn't heard yet.
    fake.github.changeToken(null);
    await _submit(tester);
    expect(fake.github.reviews, isEmpty);
    expect(find.text('Words of a1.'), findsOneWidget);
    await _press(tester, _button('Cancel'));
    await _press(tester, _number(3, '12'));
    await _type(tester, 'Single.');
    await _press(tester, _button('Add single comment'));
    expect(fake.github.singleComments, isEmpty);

    fake.github.account = 'grace';
    await workspace.githubSettingsChanged();
    await tester.pumpAndSettle();
    expect(find.text('Words of a1.'), findsNothing);
    expect(find.text('Single.'), findsNothing);
    expect(fake.github.kept[_key]!.keys, ['a1']);
    expect(fake.github.kept[('grace', _pull)] ?? {}, isEmpty);
    await tester.pump(const Duration(seconds: 10));
  });

  for (final login in ['ada', 'grace']) {
    testWidgets('a token of $login while the send is being noted stops it', (tester) async {
      final (fake, workspace) = await _open(tester, kept: _device([_note('a1')]));
      final review = _review(workspace);
      final gate = fake.github.keepGate = Completer<void>();
      final failed = review.finish('COMMENT');
      await tester.pump();
      fake.github.changeToken(login);
      final changed = workspace.githubSettingsChanged();
      gate.complete();
      await changed;
      await tester.pumpAndSettle();
      expect(await failed, isNotNull);
      expect(fake.github.reviews, isEmpty);
      expect(fake.github.kept[_key]!['a1'], isNotNull);

      // The same person's words stay, and go out with the new token.
      expect(review.holdsWords, login == 'ada');
      if (login == 'ada') {
        expect(await review.finish('COMMENT'), isNull);
        expect(fake.github.reviews, hasLength(1));
      }
      await tester.pump(const Duration(seconds: 10));
    });
  }

  testWidgets('words can be sent while GitHub doesn’t say whose the token is', (tester) async {
    final (fake, _) = await _open(tester, account: null);
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Pending words.');
    await _press(tester, _button('Add to review'));
    await _submit(tester);
    expect(fake.github.reviews.single.$4.single.body, 'Pending words.');
    await tester.pump(const Duration(seconds: 1));
  });

  for (final removed in [true, false]) {
    testWidgets('words of an unknown account never pass to the next one, '
        '${removed ? 'removed' : 'replaced'}', (tester) async {
      final (fake, workspace) = await _open(tester, account: null);
      await _press(tester, _number(2, '11'));
      await _type(tester, 'Whose words?');
      expect(await workspace.keepReviews(), [_pull]);
      if (removed) {
        await workspace.githubSettingsChanged(removed: true);
        await tester.pumpAndSettle();
        expect(find.text('Whose words?'), findsNothing);
      }
      fake.github.changeToken('grace');
      await workspace.githubSettingsChanged();
      await tester.pumpAndSettle();
      expect(find.text('Whose words?'), findsNothing);
      expect(_review(workspace).holdsWords, isFalse);
      await tester.pump(const Duration(seconds: 10));
      expect(fake.github.kept.values.where((notes) => notes.isNotEmpty), isEmpty);
    });
  }

  testWidgets('another account closes Finish review with the last one’s summary', (tester) async {
    final (fake, workspace) = await _open(tester);
    await _press(tester, _button('Finish review'));
    await _type(tester, 'Ada’s summary.');
    fake.github.changeToken('grace');
    await workspace.githubSettingsChanged();
    await tester.pumpAndSettle();
    expect(_button('Submit review'), findsNothing);
    expect(_review(workspace).holdsWords, isFalse);
    expect(fake.github.kept[_key]!.values.single.body, 'Ada’s summary.');

    await _press(tester, _button('Finish review'));
    expect(find.text('Ada’s summary.'), findsNothing);
    await tester.pump(const Duration(seconds: 10));
    expect(fake.github.kept[('grace', _pull)] ?? {}, isEmpty);
  });

  testWidgets('a summary changed while it is sent never passes to the next account', (
    tester,
  ) async {
    final (fake, workspace) = await _open(tester);
    await _press(tester, _button('Finish review'));
    await _type(tester, 'Ada’s summary.');
    final gate = fake.github.changeGate = Completer<void>();
    fake.github.writeFailures['reviewPull'] = _refused;
    await _tap(tester, _button('Submit review'));
    fake.github.changeToken('grace');
    await workspace.githubSettingsChanged();
    await tester.enterText(find.byType(TextField).last, 'Ada’s summary, longer.');
    await tester.pump(const Duration(seconds: 1));
    expect(_review(workspace).holdsWords, isFalse);

    gate.complete();
    await tester.pumpAndSettle();
    expect(_button('Submit review'), findsNothing);
    expect([
      for (final notice in workspace.notices.shown.value) notice.words,
    ], contains(startsWith('Couldn’t submit your review.')));
    await tester.pump(const Duration(seconds: 10));
    expect(fake.github.kept[('grace', _pull)] ?? {}, isEmpty);
  });

  testWidgets('a failed first read of the notes stops neither sending nor keeping', (tester) async {
    final (fake, _) = await _open(tester, prepare: (fake) => fake.github.notesFail = true);
    expect(find.textContaining('The disk can’t be read.'), findsOneWidget);
    fake.github.notesFail = false;
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Pending words.');
    await _press(tester, _button('Add to review'));
    await tester.pump(const Duration(milliseconds: 500));
    expect(fake.github.kept[_key]!.values.single.body, 'Pending words.');
    await _submit(tester);
    expect(fake.github.reviews.single.$4.single.body, 'Pending words.');
  });

  testWidgets('an approval without words goes out after a failed first read', (tester) async {
    final (fake, workspace) = await _open(tester, prepare: (fake) => fake.github.notesFail = true);
    fake.github.notesFail = false;
    expect(await _review(workspace).finish('APPROVE'), isNull);
    expect(fake.github.reviews, hasLength(1));
    await tester.pump(const Duration(seconds: 1));
  });

  testWidgets('the load after a failed first read brings the notes back beside new words', (
    tester,
  ) async {
    final (fake, workspace) = await _open(
      tester,
      kept: _device([_note('a1')]),
      prepare: (fake) => fake.github.notesFail = true,
    );
    await _press(tester, _number(3, '12'));
    await _type(tester, 'Half a tho');
    expect(find.text('Words of a1.'), findsNothing);
    fake.github.notesFail = false;
    await _review(workspace).load();
    await tester.pumpAndSettle();
    expect(find.text('Words of a1.'), findsOneWidget);
    expect(find.text('Half a tho'), findsOneWidget);
    expect(fake.github.kept[_key], hasLength(2));
  });

  testWidgets('words typed during the read after a failed one are kept', (tester) async {
    final (fake, workspace) = await _open(tester, prepare: (fake) => fake.github.notesFail = true);
    await _press(tester, _number(3, '12'));
    fake.github.notesFail = false;
    final gate = fake.github.notesGate = Completer<void>();
    final loading = _review(workspace).load();
    await tester.enterText(find.byType(TextField).last, 'Half a tho');
    gate.complete();
    await loading;
    await tester.pump(const Duration(seconds: 1));
    expect(fake.github.kept[_key]!.values.single.body, 'Half a tho');
  });

  testWidgets('a comment removed during a read stays removed', (tester) async {
    final (fake, workspace) = await _open(tester, prepare: (fake) => fake.github.notesFail = true);
    fake.github.notesFail = false;
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Pending words.');
    await _press(tester, _button('Add to review'));
    await tester.pump(const Duration(milliseconds: 500));
    expect(fake.github.kept[_key], hasLength(1));

    final gate = fake.github.notesGate = Completer<void>();
    final loading = _review(workspace).load();
    await tester.pump();
    _review(workspace).removePending(_review(workspace).pending.value.single.id);
    gate.complete();
    await loading;
    await tester.pump(const Duration(seconds: 1));
    expect(_review(workspace).holdsWords, isFalse);
    expect(fake.github.kept[_key], isEmpty);
  });

  for (final readable in [true, false]) {
    testWidgets('a token that can’t be removed${readable ? 'keeps' : 'says it lost'} words the '
        'device lacks', (tester) async {
      final (fake, workspace) = await _open(tester, account: null);
      await _press(tester, _number(2, '11'));
      await _type(tester, 'Words.');
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SingleChildScrollView(child: GitHubSettingsSection(workspace: workspace)),
          ),
        ),
      );
      await tester.pumpAndSettle();
      fake.github
        ..removeFailure = _refused
        ..notesFail = !readable;
      await _press(tester, _button('Remove…').first);
      await _press(tester, _button('Remove token'));
      expect(find.textContaining(_refused.message), findsOneWidget);
      expect(_review(workspace).holdsWords, readable);
      final notices = [for (final notice in workspace.notices.shown.value) notice.words];
      expect(notices.where((words) => words.contains('and are gone')), hasLength(readable ? 0 : 1));
      await tester.pump(const Duration(seconds: 10));
    });
  }

  testWidgets('nothing is sent when the device can’t note that it is on its way', (tester) async {
    final (fake, _) = await _open(tester, kept: _device([_note('a1')]));
    fake.github.keepFails = true;
    await _submit(tester);
    expect(fake.github.reviews, isEmpty);
    expect(
      find.textContaining(
        'couldn’t save that it is on its way. Your words are still here. The disk',
      ),
      findsOneWidget,
    );
    expect(find.textContaining('may already be on GitHub'), findsNothing);
    fake.github.keepFails = false;
    await _press(tester, _button('Submit review'));
    expect(fake.github.reviews.single.$4.single.body, 'Words of a1.');
    expect(fake.github.kept[_key], isEmpty);
  });

  testWidgets('Finish review waits for the diff it is about', (tester) async {
    final (fake, workspace) = await _open(tester);
    final gate = fake.github.filesGate = Completer<void>();
    final review = ReviewState(
      github: fake.github,
      pull: _pull,
      headSha: 'abc123',
      sync: workspace.sync.view,
    );
    addTearDown(review.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ReviewBar(workspace: workspace, review: review),
        ),
      ),
    );
    final loaded = review.load();
    await tester.pump();
    expect(tester.widget<LockedButton>(find.byType(LockedButton)).onPressed, isNull);
    expect(await review.finish('APPROVE'), isNotNull);
    expect(fake.github.reviews, isEmpty);
    gate.complete();
    await loaded;
    await tester.pumpAndSettle();
    expect(tester.widget<LockedButton>(find.byType(LockedButton)).onPressed, isNotNull);
  });

  testWidgets('a newer diff asked for never comes in under Finish review', (tester) async {
    final (fake, workspace) = await _open(tester);
    final review = _review(workspace);
    _push(fake);
    final asked = review.load();
    review.finishOpen = true;
    await asked;
    expect(review.headSha, 'abc123');
    expect(review.newCommits.value, NewCommits.waiting);
    review.finishOpen = false;
  });

  testWidgets('a comment on its way can’t be discarded', (tester) async {
    final (fake, workspace) = await _open(
      tester,
      kept: _device([_note('a1'), _note('b1', kind: 'reply', to: 77)]),
    );
    final gate = fake.github.changeGate = Completer<void>();
    await _press(tester, _button('Finish review'));
    await _tap(tester, _button('Submit review'));
    await _tap(tester, _button('Cancel'));
    final cross = find.ancestor(of: find.byIcon(AppIcons.close), matching: find.byType(Pressable));
    expect(
      tester
          .widgetList<Pressable>(cross)
          .where((each) => each.label == 'Remove pending comment')
          .single
          .onPressed,
      isNull,
    );
    for (final discard in tester.widgetList<LabelButton>(_button('Discard'))) {
      expect(discard.onPressed, isNull);
    }
    final review = _review(workspace)
      ..removePending('a1')
      ..discardAll();
    expect(review.pending.value, hasLength(1));
    // The answer is lost: the warning is still there to give.
    fake.github.writeFailures['reviewPull'] = _offline;
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.textContaining('may already be on GitHub'), findsOneWidget);
    await tester.pump(const Duration(seconds: 10));
  });

  testWidgets('a page read before the diff doesn’t call the diff old', (tester) async {
    final (fake, workspace) = await _open(
      tester,
      prepare: (fake) => fake.github.duringFileRead = () => _push(fake),
    );
    await _press(tester, _number(3, '12'));
    await _type(tester, 'Half a tho');
    await tester.pumpWidget(const SizedBox());
    await _show(tester, workspace);
    expect(find.textContaining('This is still the old diff.'), findsNothing);
    expect(find.text('Half a tho'), findsOneWidget);
    // A push after it still counts.
    fake.github.duringFileRead = null;
    _push(fake, 'fed789');
    await _show(tester, workspace, head: 'fed789');
    expect(find.textContaining('This is still the old diff.'), findsOneWidget);
  });

  testWidgets('emptying the summary of a review without an answer ends its warning', (
    tester,
  ) async {
    final (fake, _) = await _open(tester, kept: _device([_note('s1', kind: 'summary')]));
    fake.github.writeFailures['reviewPull'] = _offline;
    await _submit(tester);
    expect(find.textContaining('may already be on GitHub'), findsWidgets);
    await _type(tester, '');
    await _press(tester, _button('Cancel'));
    expect(find.textContaining('may already be on GitHub'), findsNothing);
    expect(fake.github.kept[_key], isEmpty);
  });

  testWidgets('closing asks when keeping the words doesn’t answer', (tester) async {
    final (fake, workspace) = await _open(tester);
    fake.github.keepGate = Completer<void>();
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Words.');
    final closes = mayClose(tester.element(find.byType(PullFilesTab)), workspace);
    await tester.pump(const Duration(seconds: 4));
    await tester.pumpAndSettle();
    expect(find.textContaining('Your unsent review of $_pull'), findsOneWidget);
    await _press(tester, _button('Cancel').last);
    expect(await closes, isFalse);
  });

  testWidgets('a push shows the new diff and says so', (tester) async {
    final (fake, workspace) = await _open(
      tester,
      kept: _device([_note('a1'), _note('b1', line: 12, code: 'final grid = days * 24;')]),
    );
    _push(fake);
    await _show(tester, workspace, head: 'def456');
    expect(find.text('New commits were pushed. This is the new diff.'), findsOneWidget);
    expect(find.text('final all = maybe;'), findsOneWidget);
    expect(find.byType(UnplacedCard), findsWidgets);
    expect(find.text('Words of a1.'), findsOneWidget);
    expect(find.text('Words of b1.'), findsOneWidget);
    await _press(tester, _button('Finish review'));
    await _type(tester, 'My summary.');
    await _press(tester, _button('Submit review'));
    expect(fake.github.reviewShas, ['def456']);
  });

  testWidgets('a push leaves the diff to who is typing until they ask', (tester) async {
    final (fake, workspace) = await _open(tester);
    await _press(tester, _number(2, '11'));
    await _type(tester, 'Half a tho');
    _push(fake);
    await _show(tester, workspace, head: 'def456');
    expect(find.text('final all = true;'), findsOneWidget);
    expect(find.text('Half a tho'), findsOneWidget);
    expect(find.byType(ComposerCard), findsOneWidget);
    await _press(tester, _button('Show new diff'));
    expect(find.text('final all = maybe;'), findsOneWidget);
    expect(find.byType(ComposerCard), findsNothing);
    expect(find.byType(UnplacedCard), findsOneWidget);
    expect(find.text('Half a tho'), findsOneWidget);
    expect(fake.github.kept[_key]!.values.single.body, 'Half a tho');
  });

  testWidgets('an approval names the diff on screen when a push comes meanwhile', (tester) async {
    final (fake, workspace) = await _open(tester);
    await _press(tester, _button('Finish review'));
    await _press(tester, find.text('Approve'));
    _push(fake);
    await _show(tester, workspace, head: 'def456');
    await _press(tester, _button('Submit review'));
    expect(fake.github.reviewShas, ['abc123']);
    expect(_button('Show new diff'), findsOneWidget);
  });

  testWidgets('a comment on a repeated line stays only among the same lines', (tester) async {
    final (fake, workspace) = await _open(tester);
    await _press(tester, _number(3, '12'));
    await _type(tester, 'On the grid.');
    await _press(tester, _button('Add to review'));
    expect(find.byType(PendingCard), findsOneWidget);
    // Line 12 reads as before; line 11 over it doesn't.
    _push(fake);
    await _show(tester, workspace, head: 'def456');
    expect(find.byType(PendingCard), findsNothing);
    expect(find.byType(UnplacedCard), findsOneWidget);
  });

  test('a comment stands only on lines that read as they did', () {
    final file = FakeBackend().github.pullFiles(_pull);
    return file.then((files) {
      expect(codeAt(files, const LineSpan(_path, sideRight, 11, 11)), 'final all = true;');
      expect(codeAt(files, const LineSpan(_path, sideLeft, 11, 11)), 'final all = false;');
      expect(
        codeAt(files, const LineSpan(_path, sideRight, 11, 12)),
        'final all = true;\nfinal grid = days * 24;',
      );
      expect(codeAt(files, const LineSpan(_path, sideRight, 13, 14)), isNull);
      expect(codeAt(files, const LineSpan('gone.dart', sideRight, 11, 11)), isNull);
    });
  });
}
