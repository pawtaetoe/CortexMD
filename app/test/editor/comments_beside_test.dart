// The page beside its open comments: nothing of it is covered, the lines on screen and the
// toolbar stay with it, and a page with room, a narrow window and a phone keep their place.
import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/format_toolbar.dart';
import 'package:cortexmd/src/editor/widgets/keep_place.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/threads_panel.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/app_fonts.dart';
import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

const _long =
    'A line long enough to reach the right edge of the page at every width tried here, and then '
    'to wrap at least once more when the comments take their room from it.';

Future<EditorController> _open(WidgetTester tester, Size size) async {
  final backend = FakeBackend()
    ..reviews[editorPage] = 'review'
    ..rights[editorPage] = const PageRights(access: EditAccess.edit, startsThreads: true)
    ..threads['review'] = const [
      ReviewThread(
        id: 'c1',
        title: '“Bea”',
        comments: [ThreadComment(id: 'm1', writer: 'Bea', text: 'Which one?')],
        onPage: true,
      ),
    ];
  await openPage(tester, doc([for (var at = 0; at < 60; at++) p('$at. $_long')]), backend: backend);
  tester.view.physicalSize = size;
  await tester.pumpAndSettle();
  // A phone's window shows the page in an editor of its own.
  return tester.widget<LineRow>(find.byType(LineRow).first).editor;
}

Rect _row(WidgetTester tester, EditorController editor, int index) => tester.getRect(
  find.byWidgetPredicate((each) => each is LineRow && each.lineId == editor.idAt(index)),
);

ScrollPosition _position(WidgetTester tester) => tester
    .state<ScrollableState>(
      find.descendant(of: find.byType(KeptPlaceList), matching: find.byType(Scrollable)).first,
    )
    .position;

// The first line whole on screen.
int _firstShown(WidgetTester tester, EditorController editor) {
  final edge = tester.getTopLeft(find.byType(KeptPlaceList)).dy;
  final shown = [
    for (final element in find.byType(LineRow).evaluate())
      if ((element.renderObject! as RenderBox).localToGlobal(Offset.zero).dy >= edge)
        editor.document.indexOf((element.widget as LineRow).lineId),
  ]..sort();
  return shown.first;
}

void main() {
  setUpAll(loadAppFonts);

  testDesktop('the page moves over and narrows, and comes back as they close', (tester) async {
    final editor = await _open(tester, const Size(1440, 900));
    final before = _row(tester, editor, 0);
    editor.review!.show();
    await tester.pumpAndSettle();
    final panel = tester.getRect(find.byType(ThreadsPanel));
    expect(before.right, greaterThan(panel.left), reason: 'covered without the move');
    expect(_row(tester, editor, 0).right, lessThanOrEqualTo(panel.left));

    editor.review!.close();
    await tester.pumpAndSettle();
    expect(_row(tester, editor, 0), before);
  });

  testDesktop('a page with room beside it stays where it is', (tester) async {
    final editor = await _open(tester, const Size(2200, 900));
    final before = _row(tester, editor, 0);
    editor.review!.show();
    await tester.pumpAndSettle();
    expect(before.right, lessThanOrEqualTo(tester.getRect(find.byType(ThreadsPanel)).left));
    expect(_row(tester, editor, 0), before);
  });

  for (final (name, size) in [
    ('a window with too little room', const Size(800, 900)),
    ('a phone', const Size(390, 844)),
  ]) {
    testWidgets('$name keeps its page under them', (tester) async {
      final editor = await _open(tester, size);
      final before = _row(tester, editor, 0);
      editor.review!.show();
      await tester.pumpAndSettle();
      expect(_row(tester, editor, 0), before);
    });
  }

  testDesktop('the lines on screen stay as they open and close', (tester) async {
    final editor = await _open(tester, const Size(1440, 900));
    _position(tester).jumpTo(1200);
    await tester.pumpAndSettle();
    final line = _firstShown(tester, editor);
    final top = _row(tester, editor, line).top;
    for (final turn in [editor.review!.show, editor.review!.close]) {
      turn();
      await tester.pumpAndSettle();
      expect(_row(tester, editor, line).top, moreOrLessEquals(top, epsilon: 0.5));
    }
  });

  testDesktop('the toolbar goes with its selection', (tester) async {
    final editor = await _open(tester, const Size(1440, 900));
    editor.setSelection(
      DocSelection(DocPosition(editor.idAt(3), 0), DocPosition(editor.idAt(3), 4)),
    );
    await tester.pumpAndSettle();
    editor.review!.show();
    await tester.pumpAndSettle();
    final toolbar = tester.widget<ToolbarCard>(find.byType(ToolbarCard));
    expect(toolbar.anchor, editor.selectionRect());
  });
}
