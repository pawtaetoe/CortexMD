// The faint hint on an empty paragraph: focused, or an empty page's only line. It is never
// part of the page, takes no room and is read out as the line's hint.
import 'dart:convert';

import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

const _desktop = 'Type / for blocks, @ to link a page';
const _phone = 'Tap ⊕ for blocks';

Map<String, Object?> _heading(String value) => node('heading', [text(value)], {'level': 1});

void main() {
  testWidgets('an empty page shows the hint on its only line, focused or not', (tester) async {
    await openPage(tester, doc([p('')]));
    expect(find.text(_desktop), findsOneWidget);
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pump();
    expect(find.text(_desktop), findsOneWidget);
  });

  testWidgets('with other lines, only a focused empty paragraph shows it', (tester) async {
    final (editor, _) = await openPage(tester, doc([p(''), p('second')]));
    await caret(tester, editor, 1, 0);
    expect(find.text(_desktop), findsNothing);

    await caret(tester, editor, 0, 0);
    expect(find.text(_desktop), findsOneWidget);

    await caret(tester, editor, 1, 2);
    expect(find.text(_desktop), findsNothing);
  });

  testWidgets('a letter typed takes it away, and it is not saved with the page', (tester) async {
    final (editor, backend) = await openPage(tester, doc([p(''), p('second')]));
    await caret(tester, editor, 0, 0);
    expect(find.text(_desktop), findsOneWidget);

    await typeAsPlatform(tester, 'a');
    expect(find.text(_desktop), findsNothing);
    await typeInto(tester, '', 0);
    expect(find.text(_desktop), findsOneWidget);

    await tester.pump(const Duration(seconds: 2));
    expect(bodyOf(editor), doc([p(''), p('second')]));
    expect(backend.saved.join(), isNot(contains('Type /')));
  });

  testWidgets('an empty heading, list item or quote has none', (tester) async {
    final (editor, _) = await openPage(
      tester,
      doc([
        _heading(''),
        bullets([
          [p('')],
        ]),
        node('blockquote', [p('')]),
        p('last'),
      ]),
    );
    for (final index in [0, 1, 2]) {
      await caret(tester, editor, index, 0);
      expect(find.text(_desktop), findsNothing, reason: 'line $index');
    }
  });

  testWidgets('the hint takes no room and the row stays the same height', (tester) async {
    final (editor, _) = await openPage(tester, doc([p(''), p('second')]));
    await caret(tester, editor, 1, 0);
    final without = tester.getSize(find.byType(LineRow).first);
    await caret(tester, editor, 0, 0);
    expect(find.text(_desktop), findsOneWidget);
    expect(tester.getSize(find.byType(LineRow).first), without);
    // It is drawn from the line's own left edge, where the first letter would go.
    final line = tester.getTopLeft(
      find.descendant(of: find.byType(LineRow).first, matching: find.byType(EditableText)),
    );
    expect(tester.getTopLeft(find.text(_desktop)), line);
  });

  testWidgets('a screen reader gets the hint as the line’s hint, once', (tester) async {
    final handle = tester.ensureSemantics();
    final (editor, _) = await openPage(tester, doc([p(''), p('second')]));
    await caret(tester, editor, 0, 0);
    final line = find.descendant(
      of: find.byType(LineRow).first,
      matching: find.byType(EditableText),
    );
    expect(tester.getSemantics(line).hint, _desktop);
    expect(find.bySemanticsLabel(_desktop), findsNothing);
    handle.dispose();
  });

  testWidgets('on a phone it points at the ⊕ button', (tester) async {
    await pumpShell(
      tester,
      backend: FakeBackend()..bodies[editorPage] = jsonEncode(doc([p(''), p('second')])),
      size: const Size(390, 844),
    );
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(LineRow).first);
    await tester.pumpAndSettle();
    expect(find.text(_phone), findsOneWidget);
    expect(find.text(_desktop), findsNothing);
  });

  testWidgets('a page that can’t be edited shows none', (tester) async {
    final (editor, _) = await openPage(
      tester,
      doc([p('')]),
      backend: FakeBackend()..readOnly = true,
    );
    expect(editor.editable, isFalse);
    expect(find.text(_desktop), findsNothing);
  });
}
