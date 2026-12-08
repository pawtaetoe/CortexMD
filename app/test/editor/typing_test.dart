// Typing as a desktop input method does, one character at a time on the editing state
// the platform holds: Markdown shortcuts and menus must leave the platform holding the
// line's new text, or the next key brings the old text back.
import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/inline_menu.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/tiptap.dart';

void main() {
  final page = doc([p(''), p('end')]);

  Future<EditorController> openEmptyLine(WidgetTester tester) async {
    final (editor, _) = await openPage(tester, page);
    await caret(tester, editor, 0, 0);
    return editor;
  }

  Map<String, Object?> task(String text, {required bool checked}) => node('taskList', [
    node('taskItem', [p(text)], {'checked': checked}),
  ]);

  final shortcuts = <String, Map<String, Object?>>{
    '# ': node('heading', [text('dt')], {'level': 1}),
    '## ': node('heading', [text('dt')], {'level': 2}),
    '### ': node('heading', [text('dt')], {'level': 3}),
    '- ': bullets([
      [p('dt')],
    ]),
    '* ': bullets([
      [p('dt')],
    ]),
    '1. ': node('orderedList', [
      node('listItem', [p('dt')]),
    ]),
    '3. ': node(
      'orderedList',
      [
        node('listItem', [p('dt')]),
      ],
      {'start': 3},
    ),
    '> ': node('blockquote', [p('dt')]),
    '[] ': task('dt', checked: false),
    '[ ] ': task('dt', checked: false),
    '[x] ': task('dt', checked: true),
    '```js ': node('codeBlock', [text('dt')], {'language': 'js'}),
  };

  group('Markdown shortcuts typed a key at a time', () {
    for (final MapEntry(key: trigger, value: block) in shortcuts.entries) {
      testWidgets('`$trigger` then more text gives that block holding only the text', (
        tester,
      ) async {
        final editor = await openEmptyLine(tester);

        final platform = await typeAsPlatform(tester, '${trigger}dt');

        expect(bodyOf(editor), doc([block, p('end')]));
        expect(platform, 'dt');
      });
    }

    testWidgets('`#` then a letter, with no space, stays text', (tester) async {
      final editor = await openEmptyLine(tester);

      await typeAsPlatform(tester, '#dt');

      expect(bodyOf(editor), doc([p('#dt'), p('end')]));
    });

    testWidgets('a trigger typed after other text stays text', (tester) async {
      final editor = await openEmptyLine(tester);

      final platform = await typeAsPlatform(tester, 'a [] dt');

      expect(bodyOf(editor), doc([p('a [] dt'), p('end')]));
      expect(platform, 'a [] dt');
    });
  });

  group('to-do typed as a shortcut', () {
    testWidgets('Enter at the end makes a new to-do and typing fills it', (tester) async {
      final editor = await openEmptyLine(tester);
      await typeAsPlatform(tester, '[] dt');

      await press(tester, LogicalKeyboardKey.enter);
      final platform = await typeAsPlatform(tester, 'ok');

      expect(
        bodyOf(editor),
        doc([
          node('taskList', [
            node('taskItem', [p('dt')], {'checked': false}),
            node('taskItem', [p('ok')], {'checked': false}),
          ]),
          p('end'),
        ]),
      );
      expect(platform, 'ok');
    });

    testWidgets('Backspace at its start makes it a paragraph again', (tester) async {
      final editor = await openEmptyLine(tester);
      await typeAsPlatform(tester, '[] dt');
      await caret(tester, editor, 0, 0);

      await press(tester, LogicalKeyboardKey.backspace);
      final platform = await typeAsPlatform(tester, 'x');

      expect(bodyOf(editor), doc([p('xdt'), p('end')]));
      expect(platform, 'xdt');
    });
  });

  group('menus typed a key at a time', () {
    testWidgets('`/` at a line start opens the slash menu, filtered by what follows', (
      tester,
    ) async {
      final editor = await openEmptyLine(tester);

      await typeAsPlatform(tester, '/head');

      expect(editor.inlineMenu.value?.kind, MenuKind.slash);
      expect(editor.inlineMenu.value?.query, 'head');
    });

    testWidgets('`[[` opens page search', (tester) async {
      final editor = await openEmptyLine(tester);

      await typeAsPlatform(tester, '[[Re');

      expect(editor.inlineMenu.value?.kind, MenuKind.link);
      expect(editor.inlineMenu.value?.query, 'Re');
    });

    testWidgets('`@` after a space opens page search', (tester) async {
      final editor = await openEmptyLine(tester);

      await typeAsPlatform(tester, 'see @Re');

      expect(editor.inlineMenu.value?.kind, MenuKind.link);
      expect(editor.inlineMenu.value?.trigger, '@');
    });

    testWidgets('`/` inside a word opens nothing', (tester) async {
      final editor = await openEmptyLine(tester);

      final platform = await typeAsPlatform(tester, 'and/or');

      expect(editor.inlineMenu.value, isNull);
      expect(platform, 'and/or');
    });
  });
}
