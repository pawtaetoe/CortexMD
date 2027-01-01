// A click anywhere below a page's blocks starts a new line there to type in, or goes to the
// empty one already at the end.
import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/page_links.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/tiptap.dart';

const _divider = {'type': 'horizontalRule'};

Future<void> _clickUnderLast(WidgetTester tester) async {
  final last = tester.getRect(find.byType(LineRow).last);
  await tester.tapAt(Offset(last.center.dx, last.bottom + 60));
  await tester.pumpAndSettle();
}

Future<void> _clickPageBottom(WidgetTester tester) async {
  final page = tester.getRect(find.byType(EditorView));
  await tester.tapAt(Offset(page.center.dx, page.bottom - 20));
  await tester.pumpAndSettle();
}

// The caret's line and offset.
(int, int) _caret(EditorController editor) {
  final at = editor.selectionNotifier.value!.extent;
  return (editor.document.indexOf(at.line), at.offset);
}

void main() {
  for (final (place, click) in [
    ('right under the text', _clickUnderLast),
    ('at the foot of the window', _clickPageBottom),
  ]) {
    testWidgets('a click $place adds a line to type in', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('first')]));
      await click(tester);
      expect(_caret(editor), (1, 0));

      await typeAsPlatform(tester, 'a');
      expect(bodyOf(editor), doc([p('first'), p('a')]));
    });
  }

  testWidgets('clicking again stays on the empty line', (tester) async {
    final (editor, _) = await openPage(tester, doc([p('first')]));
    await _clickUnderLast(tester);
    await _clickPageBottom(tester);
    expect(editor.lineCount, 2);
    expect(_caret(editor), (1, 0));
  });

  testWidgets('a blank page keeps its one line', (tester) async {
    final (editor, _) = await openPage(tester, doc([p('')]));
    await _clickPageBottom(tester);
    expect(editor.lineCount, 1);
    expect(_caret(editor), (0, 0));
  });

  testWidgets('under a divider the line is added too', (tester) async {
    final (editor, _) = await openPage(tester, doc([p('first'), _divider]));
    await _clickUnderLast(tester);
    expect(bodyOf(editor), doc([p('first'), _divider, p('')]));
  });

  testWidgets('under a list the line stands outside it, even after an empty item', (tester) async {
    final list = bullets([
      [p('')],
    ]);
    final (editor, _) = await openPage(tester, doc([list]));
    await _clickUnderLast(tester);
    expect(bodyOf(editor), doc([list, p('')]));
  });

  testWidgets('undo takes the line away', (tester) async {
    final (editor, _) = await openPage(tester, doc([p('first')]));
    await _clickUnderLast(tester);
    editor.undo();
    await tester.pumpAndSettle();
    expect(bodyOf(editor), doc([p('first')]));
  });

  testWidgets('a click under Linked from adds it, one on its heading does not', (tester) async {
    final backend = FakeBackend()
      ..linking['Journal.md'] = [
        const LinkingPage(path: 'Projects.md', title: 'Projects', snippet: 'See [[Journal]].'),
      ];
    final (editor, _) = await openPage(tester, doc([p('first')]), backend: backend);
    await tester.tap(find.text('Linked from'));
    await tester.pumpAndSettle();
    expect(editor.lineCount, 1);

    await _clickPageBottom(tester);
    expect(editor.lineCount, 2);
  });

  testWidgets('a click in the line or beside the page’s title adds nothing', (tester) async {
    final (editor, _) = await openPage(tester, doc([p('first')]));
    await tester.tap(find.byType(LineRow));
    await tester.pumpAndSettle();
    await tester.tapAt(tester.getTopRight(find.byType(EditorView)) + const Offset(-10, 90));
    await tester.pumpAndSettle();
    expect(editor.lineCount, 1);
  });

  testWidgets('a page that can’t be edited gets no line', (tester) async {
    final backend = FakeBackend()..readOnly = true;
    final (editor, _) = await openPage(tester, doc([p('first')]), backend: backend);
    await _clickUnderLast(tester);
    await _clickPageBottom(tester);
    expect(bodyOf(editor), doc([p('first')]));
  });
}
