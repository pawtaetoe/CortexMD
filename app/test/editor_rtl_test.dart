// Lines in Hebrew or Arabic read right to left in the editor, each line on its own,
// with their list marker or checkbox on the right; other lines stay left to right.
import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/line_direction.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/tiptap.dart';

const _hebrew = 'שלום עולם';
const _arabic = 'مرحبا بالعالم';

// The page's lines, not its title.
final _lineText = find.descendant(of: find.byType(LineRow), matching: find.byType(EditableText));

TextDirection _directionOf(WidgetTester tester, int index) =>
    tester.state<EditableTextState>(_lineText.at(index)).renderEditable.textDirection;

Rect _textBox(WidgetTester tester, int index) => tester.getRect(_lineText.at(index));

// Where the caret before a line's first character stands, from the line's left edge.
double _startX(WidgetTester tester, int index) => tester
    .state<EditableTextState>(_lineText.at(index))
    .renderEditable
    .getLocalRectForCaret(const TextPosition(offset: 0))
    .left;

void main() {
  group('lineDirection', () {
    test('a Hebrew line reads right to left', () {
      expect(lineDirection(_hebrew), TextDirection.rtl);
    });

    test('an Arabic line reads right to left', () {
      expect(lineDirection(_arabic), TextDirection.rtl);
    });

    test('a Latin line reads left to right', () {
      expect(lineDirection('hello'), TextDirection.ltr);
    });

    test('a non-Latin left-to-right script reads left to right', () {
      expect(lineDirection('привет'), TextDirection.ltr);
      expect(lineDirection('日本語'), TextDirection.ltr);
    });

    test('digits, punctuation and emoji before Hebrew leave it to the Hebrew', () {
      expect(lineDirection('12. "😀 $_hebrew'), TextDirection.rtl);
    });

    test('the first strong character wins in a mixed line', () {
      expect(lineDirection('Hi $_hebrew'), TextDirection.ltr);
      expect(lineDirection('$_hebrew hi'), TextDirection.rtl);
    });

    test('a line with no letters has no direction of its own', () {
      expect(lineDirection(''), isNull);
      expect(lineDirection('42 — 😀'), isNull);
    });
  });

  group('editor lines', () {
    testWidgets('a Hebrew paragraph lays out right to left, a Latin one left to right', (
      tester,
    ) async {
      await openPage(tester, doc([p(_hebrew), p('hello')]));

      expect(_directionOf(tester, 0), TextDirection.rtl);
      expect(_directionOf(tester, 1), TextDirection.ltr);
      // Each line's first character sits at its start side: right for Hebrew, left for Latin.
      expect(_startX(tester, 0), greaterThan(_textBox(tester, 0).width / 2));
      expect(_startX(tester, 1), lessThan(_textBox(tester, 1).width / 2));
    });

    testWidgets('an Arabic heading lays out right to left', (tester) async {
      await openPage(
        tester,
        doc([
          node('heading', [text(_arabic)], {'level': 2}),
        ]),
      );

      expect(_directionOf(tester, 0), TextDirection.rtl);
    });

    testWidgets('an Arabic bullet has its marker on the right, a Latin one on the left', (
      tester,
    ) async {
      await openPage(
        tester,
        doc([
          bullets([
            [p(_arabic)],
            [p('item')],
          ]),
        ]),
      );

      final markers = find.text('•');
      expect(tester.getCenter(markers.at(0)).dx, greaterThan(_textBox(tester, 0).right));
      expect(tester.getCenter(markers.at(1)).dx, lessThan(_textBox(tester, 1).left));
    });

    testWidgets('a Hebrew task has its checkbox on the right', (tester) async {
      await openPage(
        tester,
        doc([
          node('taskList', [
            node('taskItem', [p(_hebrew)], {'checked': false}),
          ]),
        ]),
      );

      final box = find.byIcon(AppIcons.checkboxOff);
      expect(tester.getCenter(box).dx, greaterThan(_textBox(tester, 0).right));
    });

    testWidgets('a code block stays left to right with Hebrew in it', (tester) async {
      await openPage(
        tester,
        doc([
          node('codeBlock', [text(_hebrew)], {'language': null}),
        ]),
      );

      expect(_directionOf(tester, 0), TextDirection.ltr);
    });

    testWidgets('typing Hebrew into an empty line turns it right to left, clearing turns it back', (
      tester,
    ) async {
      final (EditorController editor, _) = await openPage(tester, doc([p('')]));
      await caret(tester, editor, 0, 0);
      expect(_directionOf(tester, 0), TextDirection.ltr);

      await typeInto(tester, _hebrew, _hebrew.length);
      expect(_directionOf(tester, 0), TextDirection.rtl);

      await typeInto(tester, '', 0);
      expect(_directionOf(tester, 0), TextDirection.ltr);
    });
  });
}
