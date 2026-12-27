// The editor's menus as React has them: the toolbar's Turn into, block selection keys,
// heading folds, the slash menu's Page, File and Due date, Create page in the page-link
// menu, and the block menu's Turn into page and Move to.
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/line.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/block_handle.dart';
import 'package:cortexmd/src/editor/widgets/format_toolbar.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/page/page_picker.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show SizedBox;
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

Map<String, Object?> heading(String value, int level) =>
    node('heading', [text(value)], {'level': level});

Map<String, Object?> todo(String value) => node('taskList', [
  node('taskItem', [p(value)], {'checked': false}),
]);

Map<String, Object?> link(String target) => {
  'type': 'wikilink',
  'attrs': {'target': target, 'alias': null},
};

// Lets a notice's timer run out, so none is left when the test ends.
Future<void> outlastNotices(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 11));
  await tester.pumpAndSettle();
}

// The block menu of line `index`, through its handle.
Future<void> openBlockMenu(WidgetTester tester, int index) async {
  await tester.tap(find.byType(BlockHandle).at(index));
  await tester.pumpAndSettle();
}

// Answers the searches in `ready` at once; the others wait for `answer` or `fail`.
class _SlowSearch extends FakeBackend {
  _SlowSearch(this.ready);

  final Map<String, List<SearchHit>> ready;
  final _waiting = <String, Completer<List<SearchHit>>>{};

  @override
  Future<List<SearchHit>> search(String query) async =>
      ready[query] ?? await _waiting.putIfAbsent(query, Completer.new).future;

  void answer(String query, List<SearchHit> hits) => _waiting[query]!.complete(hits);

  void fail(String query) => _waiting[query]!.completeError(
    const BridgeError(code: 'IO', message: 'The search index can’t be read.'),
  );
}

void main() {
  group('toolbar Turn into', () {
    testWidgets('turns the selected line into a heading and keeps the selection', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('alpha beta'), p('gamma')]));
      final id = editor.idAt(0);
      editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
      await tester.pumpAndSettle();

      await tester.tap(
        find.descendant(of: find.byType(ToolbarCard), matching: find.text('Turn into')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Heading 2'));
      await tester.pumpAndSettle();

      expect(editor.lineAt(0).kind, LineKind.heading);
      expect(editor.lineAt(0).level, 2);
      expect(editor.lineAt(1).kind, LineKind.paragraph);
      expect(editor.selection, DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
      expect(find.byType(ToolbarCard), findsOneWidget);
    });

    testWidgets('opening it rebuilds no line', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('alpha'), p('beta')]));
      final id = editor.idAt(0);
      editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
      await tester.pumpAndSettle();

      final counts = BuildCounts()..start();
      await tester.tap(
        find.descendant(of: find.byType(ToolbarCard), matching: find.text('Turn into')),
      );
      await tester.pumpAndSettle();
      counts.stop();

      expect(find.text('Heading 1'), findsOneWidget);
      expect(counts.of(LineBody), 0);
      expect(counts.of(LineRow), 0);
      expect(counts.of(PageBody), 0);
    });
  });

  group('block selection', () {
    testWidgets('Esc selects the block, Shift+Down reaches the next, Delete removes both', (
      tester,
    ) async {
      final (editor, _) = await openPage(tester, doc([p('one'), p('two'), p('three')]));
      await caret(tester, editor, 0, 1);

      await press(tester, LogicalKeyboardKey.escape);
      expect(editor.selectingBlocks, isTrue);
      expect(editor.handleOf(editor.idAt(0))!.blockSelected.value, isTrue);
      expect(editor.handleOf(editor.idAt(1))!.blockSelected.value, isFalse);
      // The caret goes while blocks are selected.
      expect(editor.handleOf(editor.idAt(0))!.focusNode!.hasFocus, isFalse);
      expect(editor.blocksFocus.hasFocus, isTrue);

      await press(tester, LogicalKeyboardKey.arrowDown, shift: true);
      expect(editor.handleOf(editor.idAt(1))!.blockSelected.value, isTrue);
      await press(tester, LogicalKeyboardKey.arrowDown, shift: true);
      await press(tester, LogicalKeyboardKey.arrowUp, shift: true);
      expect(editor.handleOf(editor.idAt(2))!.blockSelected.value, isFalse);

      await press(tester, LogicalKeyboardKey.delete);
      expect(bodyOf(editor), doc([p('three')]));
      expect(editor.selectingBlocks, isFalse);

      editor.undo();
      await tester.pump();
      expect(bodyOf(editor), doc([p('one'), p('two'), p('three')]));
    });

    testWidgets('a whole list item is one block, and Enter types after the last reached', (
      tester,
    ) async {
      final (editor, _) = await openPage(
        tester,
        doc([
          bullets([
            [p('a')],
            [p('b')],
          ]),
          p('after'),
        ]),
      );
      await caret(tester, editor, 1, 1);

      await press(tester, LogicalKeyboardKey.escape);
      await press(tester, LogicalKeyboardKey.enter);

      expect(editor.selectingBlocks, isFalse);
      expect(editor.selection, DocSelection.collapsed(DocPosition(editor.idAt(1), 1)));
      expect(bodyOf(editor)['content'], hasLength(2));
    });

    testWidgets('Esc again goes back to typing where the caret was', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('one'), p('two')]));
      await caret(tester, editor, 1, 2);

      await press(tester, LogicalKeyboardKey.escape);
      await press(tester, LogicalKeyboardKey.escape);

      expect(editor.selectingBlocks, isFalse);
      expect(sliceOf(editor, 1), const TextSelection.collapsed(offset: 2));
    });

    testWidgets('selecting and extending rebuilds no row, only tints', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('one'), p('two'), p('three')]));
      await caret(tester, editor, 0, 1);

      final counts = BuildCounts()..start();
      await press(tester, LogicalKeyboardKey.escape);
      await press(tester, LogicalKeyboardKey.arrowDown, shift: true);
      await tester.pumpAndSettle();
      counts.stop();

      expect(counts.of(LineBody), 0);
      expect(counts.of(LineRow), 0);
      expect(counts.of(PageBody), 0);
    });
  });

  group('heading folds', () {
    final page = doc([
      heading('Plan', 1),
      p('first'),
      heading('Detail', 2),
      p('second'),
      heading('Next', 1),
      p('third'),
    ]);

    testWidgets('the caret folds a section to the next heading of its level, kept on the device', (
      tester,
    ) async {
      final (editor, backend) = await openPage(tester, page);
      editor.hoveredLine.value = editor.idAt(0);
      await tester.pumpAndSettle();

      final counts = BuildCounts()..start();
      await tester.tap(find.bySemanticsLabel('Collapse section').first);
      await tester.pumpAndSettle();
      counts.stop();

      expect(find.text('first'), findsNothing);
      expect(find.text('second'), findsNothing);
      expect(find.text('third'), findsOneWidget);
      // Only the heading rebuilds; the rows it hid leave the list unbuilt.
      expect(counts.of(LineBody), 1);
      expect(counts.of(PageBody), 0);
      expect(bodyOf(editor), page);
      final kept = backend.device.read('folds:/vault') as Map;
      expect(kept['Journal.md'], ['1:0:Plan']);

      await tester.tap(find.bySemanticsLabel('Expand section').first);
      await tester.pumpAndSettle();
      expect(find.text('second'), findsOneWidget);
      expect((backend.device.read('folds:/vault') as Map).containsKey('Journal.md'), isFalse);
    });

    testWidgets('a page opens with the folds kept for it', (tester) async {
      final backend = FakeBackend();
      backend.device.write('folds:/vault', {
        'Journal.md': ['2:0:Detail'],
      });
      await openPage(tester, page, backend: backend);

      expect(find.text('first'), findsOneWidget);
      expect(find.text('second'), findsNothing);
      expect(find.text('third'), findsOneWidget);
    });

    testWidgets('Delete at the end of a folded heading shows its section', (tester) async {
      final (editor, _) = await openPage(tester, page);
      editor.toggleFold(editor.idAt(4));
      await caret(tester, editor, 4, 4);

      await press(tester, LogicalKeyboardKey.delete);

      expect(editor.isFolded(editor.idAt(4)), isFalse);
      expect(bodyOf(editor), page);
    });

    testWidgets('the block menu folds, and Esc selects a folded heading with its section', (
      tester,
    ) async {
      final (editor, _) = await openPage(tester, page);
      await openBlockMenu(tester, 0);
      await tester.tap(find.text('Collapse section'));
      await tester.pumpAndSettle();
      expect(editor.isFolded(editor.idAt(0)), isTrue);

      await caret(tester, editor, 0, 1);
      await press(tester, LogicalKeyboardKey.escape);
      await press(tester, LogicalKeyboardKey.backspace);

      expect(bodyOf(editor), doc([heading('Next', 1), p('third')]));
    });

    testWidgets('a caret put in a folded section unfolds it', (tester) async {
      final (editor, _) = await openPage(tester, page);
      editor.toggleFold(editor.idAt(0));
      await tester.pumpAndSettle();

      await caret(tester, editor, 1, 0);
      await tester.pumpAndSettle();

      expect(editor.isFolded(editor.idAt(0)), isFalse);
      expect(find.text('first'), findsOneWidget);
    });
  });

  group('slash menu', () {
    testWidgets('Due date puts today on a to-do and selects it; it is not offered off one', (
      tester,
    ) async {
      final (editor, _) = await openPage(tester, doc([todo('Call'), p('note')]));
      await caret(tester, editor, 1, 4);
      await typeAsPlatform(tester, ' /due');
      await tester.pumpAndSettle();
      expect(find.text('Due date'), findsNothing);
      await press(tester, LogicalKeyboardKey.escape);

      await caret(tester, editor, 0, 4);
      await typeAsPlatform(tester, ' /due');
      await tester.pumpAndSettle();
      await press(tester, LogicalKeyboardKey.enter);

      final line = editor.lineAt(0).text;
      expect(line, matches(RegExp(r'^Call 📅 \d{4}-\d{2}-\d{2}$')));
      final today = DateTime.now().toIso8601String().substring(0, 10);
      expect(line.endsWith(today), isTrue);
      expect(sliceOf(editor, 0), TextSelection(baseOffset: 8, extentOffset: 18));
    });

    testWidgets('Page makes an Untitled sub-page, links it on its own line and opens it', (
      tester,
    ) async {
      final (editor, backend) = await openPage(tester, doc([p('')]));
      await caret(tester, editor, 0, 0);
      await typeAsPlatform(tester, '/page');
      await tester.pumpAndSettle();
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(backend.pages['local']!['Journal/Untitled.md'], 'Untitled');
      expect(
        bodyOf(editor),
        doc([
          node('paragraph', [link('Journal/Untitled')]),
        ]),
      );
      final shown = shellWorkspace(tester).tabs.current.value;
      expect(shown, isA<PageTarget>().having((page) => page.path, 'path', 'Journal/Untitled.md'));
    });

    testWidgets('the row for images and files is named Image or file, and /image finds it', (
      tester,
    ) async {
      final (editor, _) = await openPage(tester, doc([p('')]));
      await caret(tester, editor, 0, 0);
      await typeAsPlatform(tester, '/image');
      await tester.pumpAndSettle();
      expect(find.text('Image or file'), findsOneWidget);
      expect(find.text('File'), findsNothing);
    });

    testWidgets('File takes the trigger out and asks for files', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('a ')]));
      expect(editor.chooseFiles, isNotNull);
      var asked = 0;
      editor.chooseFiles = () => asked++;
      await caret(tester, editor, 0, 2);
      await typeAsPlatform(tester, '/file');
      await tester.pumpAndSettle();
      await press(tester, LogicalKeyboardKey.enter);

      expect(asked, 1);
      expect(bodyOf(editor), doc([p('a ')]));
    });
  });

  group('page-link menu', () {
    testWidgets('`[[` offers Create for a new name, which makes the page and links it', (
      tester,
    ) async {
      final (editor, backend) = await openPage(tester, doc([p('')]));
      await caret(tester, editor, 0, 0);
      await typeAsPlatform(tester, '[[Garden ideas');
      await tester.pumpAndSettle();

      expect(find.text('Create “Garden ideas”'), findsOneWidget);
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(backend.pages['local']!['Journal/Garden ideas.md'], 'Garden ideas');
      expect(
        bodyOf(editor),
        doc([
          node('paragraph', [link('Journal/Garden ideas')]),
        ]),
      );
    });

    testWidgets('no Create for a name a page has', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('')]));
      await caret(tester, editor, 0, 0);
      await typeAsPlatform(tester, '@Reading list');
      await tester.pumpAndSettle();

      expect(find.textContaining('Create'), findsNothing);
      expect(find.text('Reading list'), findsWidgets);
    });

    group('while its search is out,', () {
      const recipes = SearchHit(path: 'Recipes.md', title: 'Recipes', snippet: '');
      const reading = SearchHit(path: 'Reading list.md', title: 'Reading list', snippet: '');
      const recaps = SearchHit(path: 'Recaps.md', title: 'Recaps', snippet: '');
      Map<String, Object?> linkTo(String target) => doc([
        node('paragraph', [link(target)]),
      ]);

      // `Re` typed and answered with Reading list, then `Recipes`; then `c`, whose answer
      // is held back.
      Future<(EditorController, _SlowSearch)> typeRec(WidgetTester tester) async {
        final backend = _SlowSearch({
          'R': [reading, recipes],
          'Re': [reading, recipes],
        });
        final (editor, _) = await openPage(tester, doc([p('')]), backend: backend);
        await caret(tester, editor, 0, 0);
        await typeAsPlatform(tester, '[[Re');
        await tester.pumpAndSettle();
        await typeInto(tester, '[[Rec', 5);
        return (editor, backend);
      }

      testWidgets('Enter waits, then links the page found for all that was typed', (tester) async {
        final (editor, backend) = await typeRec(tester);
        await press(tester, LogicalKeyboardKey.enter);
        expect(bodyOf(editor), doc([p('[[Rec')]));

        backend.answer('Rec', [recipes]);
        await tester.pumpAndSettle();
        expect(bodyOf(editor), linkTo('Recipes'));
        expect(editor.inlineMenu.value, isNull);
      });

      testWidgets('a double Enter links once and breaks no line', (tester) async {
        final (editor, backend) = await typeRec(tester);
        await press(tester, LogicalKeyboardKey.enter);
        await press(tester, LogicalKeyboardKey.enter);

        backend.answer('Rec', [recipes]);
        await tester.pumpAndSettle();
        expect(bodyOf(editor), linkTo('Recipes'));
      });

      testWidgets('Enter before the first answer breaks no line', (tester) async {
        final backend = _SlowSearch({});
        final (editor, _) = await openPage(tester, doc([p('')]), backend: backend);
        await caret(tester, editor, 0, 0);
        await typeAsPlatform(tester, '[[R');
        await press(tester, LogicalKeyboardKey.enter);
        expect(bodyOf(editor), doc([p('[[R')]));

        backend.answer('R', [reading]);
        await tester.pumpAndSettle();
        expect(bodyOf(editor), linkTo('Reading list'));
      });

      testWidgets('typing on forgets the Enter', (tester) async {
        final (editor, backend) = await typeRec(tester);
        await press(tester, LogicalKeyboardKey.enter);
        await typeInto(tester, '[[Reca', 6);

        backend
          ..answer('Rec', [recipes])
          ..answer('Reca', [recaps]);
        await tester.pumpAndSettle();
        expect(bodyOf(editor), doc([p('[[Reca')]));
        await press(tester, LogicalKeyboardKey.enter);
        expect(bodyOf(editor), linkTo('Recaps'));
      });

      testWidgets('an answer after Esc links nothing and keeps the menu shut', (tester) async {
        final (editor, backend) = await typeRec(tester);
        await press(tester, LogicalKeyboardKey.enter);
        await press(tester, LogicalKeyboardKey.escape);

        backend.answer('Rec', [recipes]);
        await tester.pumpAndSettle();
        expect(bodyOf(editor), doc([p('[[Rec')]));
        expect(editor.inlineMenu.value, isNull);
      });

      testWidgets('an answer after the page closed is quiet', (tester) async {
        final (_, backend) = await typeRec(tester);
        await tester.pumpWidget(const SizedBox());

        backend.answer('Rec', [recipes]);
        await tester.pump();
        expect(tester.takeException(), isNull);
        await outlastNotices(tester);
      });

      testWidgets('the row chosen by the arrows stays that page as the answer moves it', (
        tester,
      ) async {
        final (editor, backend) = await typeRec(tester);
        await press(tester, LogicalKeyboardKey.arrowDown);
        backend.answer('Rec', [reading, recaps, recipes]);
        await tester.pumpAndSettle();

        await press(tester, LogicalKeyboardKey.enter);
        expect(bodyOf(editor), linkTo('Recipes'));
      });

      testWidgets('a chosen row the answer leaves out links nothing until another is chosen', (
        tester,
      ) async {
        final (editor, backend) = await typeRec(tester);
        await press(tester, LogicalKeyboardKey.arrowDown);
        await press(tester, LogicalKeyboardKey.enter);
        backend.answer('Rec', [reading, recaps]);
        await tester.pumpAndSettle();
        await press(tester, LogicalKeyboardKey.enter);
        expect(bodyOf(editor), doc([p('[[Rec')]));

        // Up from none is the last row, Create, then the page over it.
        await press(tester, LogicalKeyboardKey.arrowUp);
        await press(tester, LogicalKeyboardKey.arrowUp);
        await press(tester, LogicalKeyboardKey.enter);
        expect(bodyOf(editor), linkTo('Recaps'));
      });

      testWidgets('a page pressed in the list is the one linked', (tester) async {
        final (editor, backend) = await typeRec(tester);
        await tester.tap(find.text('Recipes'));
        await tester.pumpAndSettle();
        expect(bodyOf(editor), linkTo('Recipes'));

        backend.answer('Rec', [reading]);
        await tester.pumpAndSettle();
        expect(bodyOf(editor), linkTo('Recipes'));
      });

      testWidgets('Create makes no second page with a name one has', (tester) async {
        final (_, backend) = await typeRec(tester);
        await tester.tap(find.text('Create “Rec”'));
        await tester.pumpAndSettle();

        backend.answer('Rec', [const SearchHit(path: 'Rec.md', title: 'Rec', snippet: '')]);
        await tester.pumpAndSettle();
        expect(backend.pages['local'], isNot(contains('Journal/Rec.md')));
      });

      testWidgets('Create waits, then makes and links the page once', (tester) async {
        final (editor, backend) = await typeRec(tester);
        await tester.tap(find.text('Create “Rec”'));
        await tester.tap(find.text('Create “Rec”'));
        await tester.pump();

        backend.answer('Rec', [recipes]);
        await tester.pumpAndSettle();
        expect(backend.pages['local'], contains('Journal/Rec.md'));
        expect(bodyOf(editor), linkTo('Journal/Rec'));
      });

      testWidgets('a search that fails says so and links nothing', (tester) async {
        final (editor, backend) = await typeRec(tester);
        await press(tester, LogicalKeyboardKey.enter);
        backend.fail('Rec');
        await tester.pumpAndSettle();

        expect(bodyOf(editor), doc([p('[[Rec')]));
        expect(find.text('Reading list'), findsNWidgets(1), reason: 'only in the sidebar');
        expect(find.text('Couldn’t search your pages'), findsOneWidget);
      });
    });
  });

  group('block menu pages', () {
    testWidgets('Turn into page moves the block to a sub-page linked in its place', (tester) async {
      final (editor, backend) = await openPage(
        tester,
        doc([p('Keep'), p('Garden plans'), p('end')]),
      );
      await openBlockMenu(tester, 1);
      await tester.tap(find.text('Turn into page'));
      await tester.pumpAndSettle();

      final (path, rev, body, blocks, to, title) = backend.movedBlocks.single;
      expect(
        (path, rev, to, title),
        ('Journal.md', 'rev-0', 'Journal/Garden plans.md', 'Garden plans'),
      );
      expect(jsonDecode(blocks), doc([p('Garden plans')]));
      expect(
        jsonDecode(body),
        doc([
          p('Keep'),
          node('paragraph', [link('Journal/Garden plans')]),
          p('end'),
        ]),
      );
      expect(bodyOf(editor), jsonDecode(body));
      expect(find.text('Turned into a page'), findsOneWidget);
      await outlastNotices(tester);
    });

    testWidgets('a list item turned into a page keeps its place in the list', (tester) async {
      final (_, backend) = await openPage(
        tester,
        doc([
          bullets([
            [p('one')],
            [p('two')],
          ]),
        ]),
      );
      await openBlockMenu(tester, 1);
      await tester.tap(find.text('Turn into page'));
      await tester.pumpAndSettle();

      final body = jsonDecode(backend.movedBlocks.single.$3);
      expect(
        body,
        doc([
          bullets([
            [p('one')],
            [
              node('paragraph', [link('Journal/two')]),
            ],
          ]),
        ]),
      );
      await outlastNotices(tester);
    });

    testWidgets('Move to… sends the block to the end of the page picked', (tester) async {
      final (editor, backend) = await openPage(tester, doc([p('Keep'), p('Buy seeds')]));
      await openBlockMenu(tester, 1);
      await tester.tap(find.text('Move to…'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(of: find.byType(PagePicker), matching: find.text('Reading list')),
      );
      await tester.pumpAndSettle();

      final (_, _, body, blocks, to, title) = backend.movedBlocks.single;
      expect((to, title), ('Reading list.md', null));
      expect(jsonDecode(blocks), doc([p('Buy seeds')]));
      expect(jsonDecode(body), doc([p('Keep')]));
      expect(bodyOf(editor), doc([p('Keep')]));
      expect(find.text('Moved to Reading list'), findsOneWidget);
      await outlastNotices(tester);
    });

    testWidgets('an empty line offers neither', (tester) async {
      await openPage(tester, doc([p('Keep'), p('')]));
      await openBlockMenu(tester, 1);

      expect(find.text('Turn into page'), findsNothing);
      expect(find.text('Move to…'), findsNothing);
    });

    testWidgets('a failed move leaves the page as it was and says why', (tester) async {
      final (editor, backend) = await openPage(tester, doc([p('Keep'), p('Plans')]));
      backend.failNext = 'The page changed meanwhile.';
      await openBlockMenu(tester, 1);
      await tester.tap(find.text('Turn into page'));
      await tester.pumpAndSettle();

      expect(bodyOf(editor), doc([p('Keep'), p('Plans')]));
      expect(find.textContaining('Couldn’t move the block.'), findsOneWidget);
      await outlastNotices(tester);
    });
  });
}
