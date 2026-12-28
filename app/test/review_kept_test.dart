// Unsent review words kept on the device: they come back after the app ends, for their account
// and pull request only, stay on their own line or are shown apart, go once GitHub has them or
// they are discarded, and are never sent twice or on their own.
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/github_pulls.dart';
import 'package:cortexmd/src/state/diff_rows.dart';
import 'package:cortexmd/src/state/review_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/close_guard.dart';
import 'package:cortexmd/src/ui/github/diff_comments.dart';
import 'package:cortexmd/src/ui/github/diff_view.dart';
import 'package:cortexmd/src/ui/github/pull_files_tab.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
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
}) async {
  final fake = FakeBackend();
  fake.github.account = account;
  if (kept != null) fake.github.kept = kept;
  await pumpShell(tester, backend: fake, size: const Size(1200, 900));
  final workspace = shellWorkspace(tester);
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: PullFilesTab(workspace: workspace, pull: pull, headSha: 'abc123'),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (fake, workspace);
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
  int line = 11,
  int? to,
}) => ReviewNote(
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
        _note('b1', code: 'final all = maybe;'),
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
