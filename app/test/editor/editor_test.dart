// The block editor behind the page view: keys, the selection across lines, the clipboard,
// saving, and how little a keystroke rebuilds. The fake md-codec passes JSON through, so
// "Markdown" here is the document itself.
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/line.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

void main() {
  final three = doc([p('alpha'), p('beta'), p('gamma')]);

  group('selection across lines', () {
    // Shift+Right from `alp|ha` to `b|eta`: two moves inside the line, then two across.
    Future<EditorController> selectIntoSecond(WidgetTester tester) async {
      final (editor, _) = await openPage(tester, three);
      await caret(tester, editor, 0, 3);
      for (var i = 0; i < 4; i++) {
        await press(tester, LogicalKeyboardKey.arrowRight, shift: true);
      }
      return editor;
    }

    testWidgets('Shift+Right past the end of a line carries on into the next', (tester) async {
      final editor = await selectIntoSecond(tester);

      expect(
        editor.selection,
        DocSelection(DocPosition(editor.idAt(0), 3), DocPosition(editor.idAt(1), 1)),
      );
      expect(sliceOf(editor, 0), const TextSelection(baseOffset: 3, extentOffset: 5));
      expect(sliceOf(editor, 1), const TextSelection(baseOffset: 0, extentOffset: 1));
      expect(sliceOf(editor, 2).isValid, isFalse);
    });

    testWidgets('Shift+Up from the second line selects back into the first', (tester) async {
      final (editor, _) = await openPage(tester, three);
      await caret(tester, editor, 1, 2);

      await press(tester, LogicalKeyboardKey.arrowUp, shift: true);

      expect(editor.selection!.isCrossLine, isTrue);
      expect(editor.selection!.extent.line, editor.idAt(0));
      expect(sliceOf(editor, 1), const TextSelection(baseOffset: 2, extentOffset: 0));
    });

    testWidgets('a drag held at the bottom edge scrolls on and selects further', (tester) async {
      final (editor, _) = await openPage(
        tester,
        doc([for (var line = 0; line < 80; line++) p('Line $line of a long page')]),
      );
      final list = find.descendant(of: find.byType(EditorView), matching: find.byType(Scrollable));
      final scroll = tester.state<ScrollableState>(list.first).position;
      final bottom = tester.getRect(list.first).bottom;
      final start = tester.getTopLeft(find.text('Line 2 of a long page')) + const Offset(4, 8);

      final mouse = await tester.startGesture(start, kind: PointerDeviceKind.mouse);
      await mouse.moveBy(const Offset(40, 0));
      await mouse.moveTo(Offset(start.dx + 40, bottom - 8));
      await tester.pump(const Duration(milliseconds: 400));
      final scrolled = scroll.pixels;
      final reached = editor.selection!.extent.line;
      await tester.pump(const Duration(milliseconds: 400));
      await mouse.up();
      await tester.pump();

      expect(scrolled, greaterThan(0));
      expect(scroll.pixels, greaterThan(scrolled));
      expect(
        editor.document.indexOf(editor.selection!.extent.line),
        greaterThan(editor.document.indexOf(reached)),
      );
    });

    testWidgets('a plain arrow collapses the selection to its end that way', (tester) async {
      final editor = await selectIntoSecond(tester);

      await press(tester, LogicalKeyboardKey.arrowLeft);

      expect(editor.selection, DocSelection.collapsed(DocPosition(editor.idAt(0), 3)));
      expect(sliceOf(editor, 1).isValid, isFalse);
    });

    testWidgets('Backspace deletes the selection and joins its lines', (tester) async {
      final editor = await selectIntoSecond(tester);

      await press(tester, LogicalKeyboardKey.backspace);

      expect(bodyOf(editor), doc([p('alpeta'), p('gamma')]));
      expect(editor.selection, DocSelection.collapsed(DocPosition(editor.idAt(0), 3)));
    });

    testWidgets('a key typed over the selection replaces it, undone in one step', (tester) async {
      final editor = await selectIntoSecond(tester);

      await press(tester, LogicalKeyboardKey.keyX);
      await typeInto(tester, 'alpXeta', 4);

      expect(bodyOf(editor), doc([p('alpXeta'), p('gamma')]));

      await press(tester, LogicalKeyboardKey.keyZ, control: true);

      expect(bodyOf(editor), three);
    });

    testWidgets('text an input method puts over the first slice replaces the selection', (
      tester,
    ) async {
      final editor = await selectIntoSecond(tester);

      await typeInto(tester, 'alpX', 4);

      expect(bodyOf(editor), doc([p('alpXeta'), p('gamma')]));
      expect(editor.selection, DocSelection.collapsed(DocPosition(editor.idAt(0), 4)));
    });

    testWidgets('Ctrl+A twice selects the whole page', (tester) async {
      final (editor, _) = await openPage(tester, three);
      await caret(tester, editor, 1, 1);

      await press(tester, LogicalKeyboardKey.keyA, control: true);
      await press(tester, LogicalKeyboardKey.keyA, control: true);

      expect(
        editor.selection,
        DocSelection(DocPosition(editor.idAt(0), 0), DocPosition(editor.idAt(2), 5)),
      );
    });

    testWidgets('Ctrl+C copies the selected lines through md-codec', (tester) async {
      final clipboard = FakeClipboard(tester);
      await selectIntoSecond(tester);

      await press(tester, LogicalKeyboardKey.keyC, control: true);

      expect(jsonDecode(clipboard.text!), doc([p('ha'), p('b')]));
    });

    testWidgets('Ctrl+V of several blocks splits the line around them', (tester) async {
      final clipboard = FakeClipboard(tester)..text = jsonEncode(doc([p('one'), p('two')]));
      final (editor, _) = await openPage(tester, doc([p('alpha')]));
      await caret(tester, editor, 0, 2);

      await press(tester, LogicalKeyboardKey.keyV, control: true);
      await tester.pump();

      expect(clipboard.text, isNotNull);
      expect(bodyOf(editor), doc([p('alone'), p('twopha')]));
    });

    testWidgets('Ctrl+B bolds every part of the selection', (tester) async {
      final editor = await selectIntoSecond(tester);

      await press(tester, LogicalKeyboardKey.keyB, control: true);

      expect(
        bodyOf(editor),
        doc([
          node('paragraph', [
            text('alp'),
            text('ha', ['bold']),
          ]),
          node('paragraph', [
            text('b', ['bold']),
            text('eta'),
          ]),
          p('gamma'),
        ]),
      );
    });
  });

  testWidgets('Ctrl+U underlines the selection, and again takes it off', (tester) async {
    final (editor, _) = await openPage(tester, three);
    final id = editor.idAt(1);
    editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 4)));
    await tester.pump();

    await press(tester, LogicalKeyboardKey.keyU, control: true);
    expect(
      bodyOf(editor),
      doc([
        p('alpha'),
        node('paragraph', [
          text('beta', ['underline']),
        ]),
        p('gamma'),
      ]),
    );

    await press(tester, LogicalKeyboardKey.keyU, control: true);
    expect(bodyOf(editor), three);
  });

  group('lines', () {
    testWidgets('Enter splits the line and Backspace joins it back', (tester) async {
      final (editor, _) = await openPage(tester, three);
      await caret(tester, editor, 0, 2);

      await press(tester, LogicalKeyboardKey.enter);

      expect(bodyOf(editor), doc([p('al'), p('pha'), p('beta'), p('gamma')]));
      expect(editor.selection, DocSelection.collapsed(DocPosition(editor.idAt(1), 0)));

      await tester.pump();
      await press(tester, LogicalKeyboardKey.backspace);

      expect(bodyOf(editor), three);
    });

    testWidgets('Tab nests a list item and Shift+Tab takes it back out', (tester) async {
      final flat = doc([
        bullets([
          [p('a')],
          [p('b')],
        ]),
      ]);
      final (editor, _) = await openPage(tester, flat);
      await caret(tester, editor, 1, 0);

      await press(tester, LogicalKeyboardKey.tab);

      expect(
        bodyOf(editor),
        doc([
          bullets([
            [
              p('a'),
              bullets([
                [p('b')],
              ]),
            ],
          ]),
        ]),
      );

      await press(tester, LogicalKeyboardKey.tab, shift: true);

      expect(bodyOf(editor), flat);
    });

    testWidgets('Down at the end of a line moves into the next one', (tester) async {
      final (editor, _) = await openPage(tester, three);
      await caret(tester, editor, 0, 5);

      await press(tester, LogicalKeyboardKey.arrowDown);

      expect(editor.selection!.base.line, editor.idAt(1));
    });

    testWidgets('`## ` typed at the start of a line makes it a heading', (tester) async {
      final (editor, _) = await openPage(tester, three);
      await caret(tester, editor, 0, 0);

      await typeInto(tester, '## alpha', 3);

      expect(editor.lineAt(0).kind, LineKind.heading);
      expect(editor.lineAt(0).text, 'alpha');
    });

    testWidgets('Ctrl+Z undoes a run of typing and Ctrl+Shift+Z redoes it', (tester) async {
      final (editor, _) = await openPage(tester, three);
      await caret(tester, editor, 0, 5);
      await typeInto(tester, 'alpha!', 6);
      await typeInto(tester, 'alpha!?', 7);

      await press(tester, LogicalKeyboardKey.keyZ, control: true);

      expect(bodyOf(editor), three);

      await press(tester, LogicalKeyboardKey.keyZ, control: true, shift: true);

      expect(editor.lineAt(0).text, 'alpha!?');
    });
  });

  group('saving', () {
    testWidgets('an edit is saved after a pause as md-codec writes the document', (tester) async {
      final (editor, backend) = await openPage(tester, three);
      await caret(tester, editor, 2, 5);
      await typeInto(tester, 'gamma ray', 9);

      await tester.pump(const Duration(milliseconds: 700));
      expect(backend.saved, isEmpty);

      await tester.pump(const Duration(milliseconds: 200));
      expect(backend.saved, [editor.toJsonString()]);
      expect(jsonDecode(backend.saved.single), doc([p('alpha'), p('beta'), p('gamma ray')]));
      await tester.pumpAndSettle();
      expect(find.text('Saved'), findsOneWidget);
    });

    testWidgets('opening a page saves nothing', (tester) async {
      final (_, backend) = await openPage(tester, three);

      await tester.pump(const Duration(seconds: 2));

      expect(backend.saved, isEmpty);
    });
  });

  group('render scope', () {
    testWidgets('a keystroke rebuilds only its own line', (tester) async {
      final (editor, _) = await openPage(tester, three);
      await caret(tester, editor, 1, 4);

      final counts = BuildCounts()..start();
      await typeInto(tester, 'betas', 5);
      counts.stop();

      expect(counts.of(EditableText), 1);
      expect(counts.of(LineBody), 0);
      expect(counts.of(LineRow), 0);
      expect(counts.of(PageBody), 0);
    });

    testWidgets('Shift+Down across lines rebuilds only the lines selected', (tester) async {
      final (editor, _) = await openPage(tester, three);
      await caret(tester, editor, 0, 2);

      final counts = BuildCounts()..start();
      await press(tester, LogicalKeyboardKey.arrowDown, shift: true);
      counts.stop();

      expect(editor.selection!.isCrossLine, isTrue);
      expect(counts.of(EditableText), 2);
      expect(counts.of(LineBody), 0);
      expect(counts.of(PageBody), 0);
    });

    testWidgets('Enter rebuilds no row but those of the split line', (tester) async {
      final (editor, _) = await openPage(tester, three);
      await caret(tester, editor, 0, 2);

      final counts = BuildCounts()..start();
      await press(tester, LogicalKeyboardKey.enter);
      counts.stop();

      // The new line's row, and the split line's text; the lines below keep theirs.
      expect(counts.of(LineRow), 1);
      expect(counts.of(LineBody), 1);
      expect(counts.of(PageBody), 0);
    });
  });
}
