// Spell checking in the editor: the wavy underline, the suggestions menu a right-click
// opens, Add to dictionary and Ignore, the word being typed, and how little a result
// rebuilds. The fake checker misspells "teh" and "wrod".
import 'dart:async';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/spell_menu.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

// Long enough for a check of the lines in view to run.
Future<void> settleChecks(WidgetTester tester) async {
  await tester.pump(const Duration(milliseconds: 500));
  await tester.pump();
}

// The words line `index` draws with the wavy underline.
List<String> underlined(WidgetTester tester, EditorController editor, int index) {
  final controller = editor.handleOf(editor.idAt(index))!.controller!;
  final editable = find.byWidgetPredicate(
    (widget) => widget is EditableText && identical(widget.controller, controller),
  );
  final span = controller.buildTextSpan(context: tester.element(editable), withComposing: false);
  final words = <String>[];
  span.visitChildren((child) {
    if (child is TextSpan && child.style?.decorationStyle == TextDecorationStyle.wavy) {
      words.add(child.text ?? '');
    }
    return true;
  });
  return words;
}

// Where `word` stands in line `index`, on screen.
Offset wordAt(EditorController editor, int index, String word) {
  final handle = editor.handleOf(editor.idAt(index))!;
  final start = handle.controller!.text.indexOf(word);
  final render = handle.render!;
  final box = render
      .getBoxesForSelection(TextSelection(baseOffset: start, extentOffset: start + word.length))
      .first
      .toRect();
  return render.localToGlobal(box.center);
}

Future<void> rightClick(WidgetTester tester, Offset at) async {
  await tester.tapAt(at, buttons: kSecondaryButton, kind: PointerDeviceKind.mouse);
  await tester.pumpAndSettle();
}

void main() {
  final page = doc([
    p('I saw teh cat'),
    node('paragraph', [
      text('Run '),
      text('teh', ['code']),
      text(' now'),
    ]),
    p('all fine here'),
  ]);

  testWidgets('a misspelled word gets a wavy underline; inline code is never checked', (
    tester,
  ) async {
    final (editor, _) = await openPage(tester, page);
    await settleChecks(tester);

    expect(underlined(tester, editor, 0), ['teh']);
    expect(underlined(tester, editor, 1), isEmpty);
    expect(underlined(tester, editor, 2), isEmpty);
  });

  testWidgets('a misspelled word keeps its underline or strike with the wavy line', (tester) async {
    final (editor, _) = await openPage(
      tester,
      doc([
        node('paragraph', [
          text('teh', ['underline']),
          text(' and '),
          text('wrod', ['strike']),
          text(' plain'),
        ]),
      ]),
    );
    await settleChecks(tester);

    final controller = editor.handleOf(editor.idAt(0))!.controller!;
    final span = controller.buildTextSpan(
      context: tester.element(find.byType(EditableText).first),
      withComposing: false,
    );
    final decorations = <String, TextDecoration?>{};
    span.visitChildren((child) {
      if (child is TextSpan && child.text != null) {
        decorations[child.text!] = child.style?.decoration;
      }
      return true;
    });
    // Each word is a whole run of its own: the underline still reaches it.
    expect(underlined(tester, editor, 0), ['teh', 'wrod']);
    expect(decorations['teh'], TextDecoration.underline);
    expect(
      decorations['wrod'],
      TextDecoration.combine([TextDecoration.lineThrough, TextDecoration.underline]),
    );
    expect(decorations[' plain'], isNull);
  });

  testWidgets('a suggestion picked from the right-click menu replaces the word', (tester) async {
    final (editor, backend) = await openPage(tester, page);
    await settleChecks(tester);

    await rightClick(tester, wordAt(editor, 0, 'teh'));
    expect(find.byType(SpellMenu), findsOneWidget);
    // Under the word, not off where the page sits in the window.
    final word = wordAt(editor, 0, 'teh');
    final menu = tester.getTopLeft(find.byType(SpellMenu));
    expect(menu.dx, lessThan(word.dx));
    expect(menu.dy - word.dy, inInclusiveRange(0, 30));
    expect(find.text('the'), findsOneWidget);
    expect(find.text('ten'), findsOneWidget);
    expect(find.text('Add to dictionary'), findsOneWidget);
    expect(find.text('Ignore'), findsOneWidget);

    await tester.tap(find.text('the'));
    await tester.pumpAndSettle();

    expect(find.byType(SpellMenu), findsNothing);
    expect(editor.document[0].text, 'I saw the cat');
    await settleChecks(tester);
    expect(underlined(tester, editor, 0), isEmpty);
    expect(backend.spell.speller.added, isEmpty);
  });

  testWidgets('a right-click on a correct word opens no spelling menu', (tester) async {
    final (editor, _) = await openPage(tester, page);
    await settleChecks(tester);

    await rightClick(tester, wordAt(editor, 0, 'cat'));

    expect(find.byType(SpellMenu), findsNothing);
  });

  testWidgets('Add to dictionary takes the underline away and keeps the word', (tester) async {
    final (editor, backend) = await openPage(tester, page);
    await settleChecks(tester);

    await rightClick(tester, wordAt(editor, 0, 'teh'));
    await tester.tap(find.text('Add to dictionary'));
    await tester.pumpAndSettle();

    expect(backend.spell.speller.added, ['teh']);
    expect(underlined(tester, editor, 0), isEmpty);
    expect(editor.document[0].text, 'I saw teh cat');
  });

  testWidgets('Ignore takes the underline away for this session', (tester) async {
    final (editor, backend) = await openPage(tester, page);
    await settleChecks(tester);

    await rightClick(tester, wordAt(editor, 0, 'teh'));
    await tester.tap(find.text('Ignore'));
    await tester.pumpAndSettle();

    expect(backend.spell.speller.ignored, ['teh']);
    expect(underlined(tester, editor, 0), isEmpty);
  });

  testWidgets('the word being typed is underlined only once the caret leaves it', (tester) async {
    final (editor, _) = await openPage(tester, doc([p('all fine'), p('next')]));
    await caret(tester, editor, 0, 8);

    await typeInto(tester, 'all fine wrod', 13);
    await settleChecks(tester);
    expect(underlined(tester, editor, 0), isEmpty);

    await typeInto(tester, 'all fine wrod ', 14);
    await settleChecks(tester);
    expect(underlined(tester, editor, 0), ['wrod']);
  });

  testWidgets('turning Check spelling off takes every underline away', (tester) async {
    final (editor, _) = await openPage(tester, page);
    await settleChecks(tester);
    tester.widget<Shell>(find.byType(Shell)).workspace.spelling.setEnabled(false);
    await tester.pump();

    expect(underlined(tester, editor, 0), isEmpty);
  });

  testWidgets('a spell result rebuilds only the line it underlines', (tester) async {
    final backend = FakeBackend();
    final gate = backend.spell.speller.gate = Completer<void>();
    final (editor, _) = await openPage(tester, page, backend: backend);
    await tester.pump(const Duration(milliseconds: 100));
    expect(underlined(tester, editor, 0), isEmpty);

    final counts = BuildCounts()..start();
    gate.complete();
    // The result lands as the first frame ends and draws in the next.
    await tester.pump();
    await tester.pump();
    counts.stop();

    expect(underlined(tester, editor, 0), ['teh']);
    expect(counts.of(EditableText), 1);
    expect(counts.of(LineRow), 0);
    expect(counts.of(PageBody), 0);
  });
}
