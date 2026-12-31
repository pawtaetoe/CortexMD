// Blocks selected with Esc, and a block inside a selection across lines, take the Selected fill.
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/atom_block.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/tiptap.dart';

// The fills drawn in `within`.
Iterable<Color?> _fills(WidgetTester tester, Finder within) => tester
    .widgetList<DecoratedBox>(find.descendant(of: within, matching: find.byType(DecoratedBox)))
    .map((box) => box.decoration)
    .whereType<BoxDecoration>()
    .map((box) => box.color);

void main() {
  testWidgets('a block selected with Esc has the Selected fill', (tester) async {
    final (editor, _) = await openPage(tester, doc([p('One.'), p('Two.')]));
    await caret(tester, editor, 0, 2);
    final rows = find.byType(LineRow);
    final selected = Palette.of(tester.element(rows.first)).selected;
    expect(_fills(tester, rows.first), isNot(contains(selected)));

    await press(tester, LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(_fills(tester, rows.first), contains(selected));
    expect(_fills(tester, rows.at(1)), isNot(contains(selected)));
  });

  testWidgets('a block inside a selection across lines has the Selected fill', (tester) async {
    final (editor, _) = await openPage(
      tester,
      doc([
        p('One.'),
        {'type': 'horizontalRule'},
        p('Two.'),
      ]),
    );
    final rule = find.byType(AtomBlock);
    final selected = Palette.of(tester.element(rule)).selected;
    expect(_fills(tester, rule), isNot(contains(selected)));

    editor.setSelection(
      DocSelection(DocPosition(editor.idAt(0), 0), DocPosition(editor.idAt(2), 2)),
    );
    await tester.pumpAndSettle();
    expect(_fills(tester, rule), contains(selected));
  });
}
