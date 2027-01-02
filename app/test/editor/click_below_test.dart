// A click anywhere below a page's blocks starts a new line there to type in, or goes to the
// empty one already at the end. Sub-pages listed after the text go into it as links first, saved
// once something is typed.
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/page_links.dart';
import 'package:cortexmd/src/ui/page/sub_pages_list.dart';
import 'package:cortexmd/src/ui/kit/page_row.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';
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

FakeBackend _withSubPages(List<String> titles) {
  final backend = FakeBackend();
  for (final title in titles) {
    backend.pages['local']!['Journal/$title.md'] = title;
  }
  return backend;
}

Map<String, Object?> _linkLine(String target) => node('paragraph', [
  {
    'type': 'wikilink',
    'attrs': {'target': target, 'alias': null},
  },
]);

Finder _rowsIn(Type place) =>
    find.descendant(of: find.byType(place), matching: find.byType(PageRow));

// Past the pause after which edits are saved.
Future<void> _afterSaveDelay(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 2));
  await tester.pumpAndSettle();
}

void main() {
  group('with sub-pages after the text', () {
    for (final (kind, body) in [('blank', p('')), ('written', p('first'))]) {
      testWidgets('on a $kind page they go into it, where they stood, over the new line', (
        tester,
      ) async {
        final backend = _withSubPages(['Day 10', 'Day 9']);
        final (editor, _) = await openPage(tester, doc([body]), backend: backend);
        final before = tester.getTopLeft(find.text('Day 9'));
        await _clickPageBottom(tester);

        expect(_rowsIn(SubPagesList), findsNothing);
        expect(_rowsIn(LineRow), findsNWidgets(2));
        expect((tester.getTopLeft(find.text('Day 9')) - before).distance, lessThan(4));
        expect(_caret(editor), (3, 0));

        await typeAsPlatform(tester, 'a');
        final written = doc([
          body,
          _linkLine('Journal/Day 9'),
          _linkLine('Journal/Day 10'),
          p('a'),
        ]);
        expect(bodyOf(editor), written);
        await _afterSaveDelay(tester);
        expect(jsonDecode(backend.saved.single), written);
      });
    }

    testWidgets('nothing is saved until something is typed, nor as the page closes', (
      tester,
    ) async {
      final backend = _withSubPages(['Day 1']);
      await openPage(tester, doc([p('first')]), backend: backend);
      await _clickPageBottom(tester);
      await _afterSaveDelay(tester);
      expect(backend.saved, isEmpty);

      await _clickPageBottom(tester);
      await tester.tap(find.text('Projects').first);
      await tester.pumpAndSettle();
      await _afterSaveDelay(tester);
      expect(backend.saved, isEmpty);
    });

    testWidgets('words typed just before the click are saved without them', (tester) async {
      final backend = _withSubPages(['Day 1']);
      final (editor, _) = await openPage(tester, doc([p('first')]), backend: backend);
      await caret(tester, editor, 0, 5);
      await typeAsPlatform(tester, '!');
      await _clickPageBottom(tester);
      await _afterSaveDelay(tester);
      expect(jsonDecode(backend.saved.single), doc([p('first!')]));
      expect(_rowsIn(LineRow), findsOneWidget);
    });

    testWidgets('one undo puts them back after the text', (tester) async {
      final backend = _withSubPages(['Day 1', 'Day 2']);
      final (editor, _) = await openPage(tester, doc([p('first')]), backend: backend);
      await _clickPageBottom(tester);
      editor.undo();
      await tester.pumpAndSettle();
      expect(bodyOf(editor), doc([p('first')]));
      expect(_rowsIn(SubPagesList), findsNWidgets(2));
      await _afterSaveDelay(tester);
      expect(backend.saved, isEmpty);
    });

    testWidgets('clicking again adds none, and one already linked stays where it is', (
      tester,
    ) async {
      final backend = _withSubPages(['Day 1', 'Day 2']);
      final (editor, _) = await openPage(
        tester,
        doc([_linkLine('Journal/Day 2'), p('first')]),
        backend: backend,
      );
      await _clickPageBottom(tester);
      await _clickPageBottom(tester);
      expect(
        bodyOf(editor),
        doc([_linkLine('Journal/Day 2'), p('first'), _linkLine('Journal/Day 1'), p('')]),
      );
    });

    testWidgets('those behind Show more pages go in too', (tester) async {
      final backend = _withSubPages([for (var day = 1; day <= 51; day++) 'Day $day']);
      final (editor, _) = await openPage(tester, doc([p('first')]), backend: backend);
      editor.typeBelow();
      await tester.pumpAndSettle();
      expect(editor.lineCount, 53);
      expect(_rowsIn(SubPagesList), findsNothing);
    });

    testWidgets('another write of the page saves them first', (tester) async {
      final backend = _withSubPages(['Day 1']);
      await openPage(tester, doc([p('first')]), backend: backend);
      await _clickPageBottom(tester);
      await _afterSaveDelay(tester);
      expect(backend.saved, isEmpty);

      final saver = shellWorkspace(tester).pages.unsaved.saverOf(editorPage)!;
      await saver.exclusive((_) => backend.readPage(editorPage));
      await tester.pumpAndSettle();
      expect(
        jsonDecode(backend.saved.single),
        doc([p('first'), _linkLine('Journal/Day 1'), p('')]),
      );
    });

    testWidgets('on a page that can’t be edited they stay after the text', (tester) async {
      final backend = _withSubPages(['Day 1'])..readOnly = true;
      final (editor, _) = await openPage(tester, doc([p('first')]), backend: backend);
      await _clickPageBottom(tester);
      expect(bodyOf(editor), doc([p('first')]));
      expect(_rowsIn(SubPagesList), findsOneWidget);
    });
  });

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
