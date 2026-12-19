// The page menu's Outline…: the open page's headings, indented by level; choosing one puts
// the caret at its end and scrolls it into view, unfolding it first.
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/tiptap.dart';

Map<String, Object?> _heading(int level, String words) =>
    node('heading', [text(words)], {'level': level});

final _abc = jsonEncode(
  doc([_heading(1, 'A'), p('Under A'), _heading(2, 'B'), p('Under B'), _heading(3, 'C')]),
);

Future<void> _pump(WidgetTester tester, String body, {Size size = const Size(1440, 900)}) async {
  await pumpShell(
    tester,
    backend: FakeBackend(bodies: {'Journal.md': body}),
    size: size,
  );
  await tester.tap(find.text('Journal').first);
  await tester.pumpAndSettle();
}

Future<void> _outline(WidgetTester tester) async {
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Outline…'));
  await tester.pumpAndSettle();
}

Finder _inMenu(String label) =>
    find.descendant(of: find.bySemanticsLabel('Menu').last, matching: find.text(label));

EditorController _editor(WidgetTester tester) =>
    shellWorkspace(tester).pages.editorOf('Journal.md')!;

int _lineOf(WidgetTester tester, String words) {
  final document = _editor(tester).document;
  for (var at = 0; at < document.length; at++) {
    if (document[at].text == words) return document[at].id;
  }
  throw StateError('No line "$words"');
}

void _expectCaretAtEnd(WidgetTester tester, String words) {
  final line = _lineOf(tester, words);
  final editor = _editor(tester);
  expect(editor.selection, DocSelection.collapsed(DocPosition(line, words.length)));
  expect(editor.handleOf(line)!.focusNode!.hasFocus, isTrue);
}

void main() {
  testWidgets('lists the headings in order, each level further in', (tester) async {
    await _pump(tester, _abc);
    await _outline(tester);
    expect(find.text('Outline'), findsOneWidget);
    final a = tester.getTopLeft(_inMenu('A')).dx;
    final b = tester.getTopLeft(_inMenu('B')).dx;
    final c = tester.getTopLeft(_inMenu('C')).dx;
    // One 12-pixel step a level.
    expect(b - a, 12);
    expect(c - b, 12);
    expect(tester.getTopLeft(_inMenu('A')).dy, lessThan(tester.getTopLeft(_inMenu('B')).dy));
    expect(tester.getTopLeft(_inMenu('B')).dy, lessThan(tester.getTopLeft(_inMenu('C')).dy));
    expect(_inMenu('Under A'), findsNothing);
  });

  testWidgets('choosing a heading puts the caret at its end', (tester) async {
    await _pump(tester, _abc);
    await _outline(tester);
    await tester.tap(_inMenu('B'));
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('Menu'), findsNothing);
    _expectCaretAtEnd(tester, 'B');
  });

  testWidgets('choosing a folded heading unfolds it', (tester) async {
    await _pump(tester, _abc);
    final a = _lineOf(tester, 'A');
    _editor(tester).toggleFold(a);
    await tester.pumpAndSettle();
    expect(find.text('Under A'), findsNothing);
    await _outline(tester);
    await tester.tap(_inMenu('A'));
    await tester.pumpAndSettle();
    expect(_editor(tester).isFolded(a), isFalse);
    expect(find.text('Under A'), findsOneWidget);
    _expectCaretAtEnd(tester, 'A');
  });

  testWidgets('choosing a heading inside a fold opens the fold', (tester) async {
    await _pump(tester, _abc);
    final a = _lineOf(tester, 'A');
    _editor(tester).toggleFold(a);
    await tester.pumpAndSettle();
    expect(find.text('C'), findsNothing);
    await _outline(tester);
    await tester.tap(_inMenu('C'));
    await tester.pumpAndSettle();
    expect(_editor(tester).isFolded(a), isFalse);
    expect(find.text('C'), findsOneWidget);
    _expectCaretAtEnd(tester, 'C');
  });

  testWidgets('scrolls a heading far down the page into view', (tester) async {
    await _pump(
      tester,
      jsonEncode(
        doc([
          _heading(1, 'Top'),
          for (var at = 0; at < 120; at++) p('Paragraph $at'),
          _heading(2, 'Far down'),
          p('The end'),
        ]),
      ),
    );
    expect(find.text('Far down'), findsNothing);
    await _outline(tester);
    await tester.tap(_inMenu('Far down'));
    await tester.pumpAndSettle();
    final row = tester.getRect(find.text('Far down'));
    expect(row.top, greaterThanOrEqualTo(0));
    expect(row.bottom, lessThanOrEqualTo(900));
    _expectCaretAtEnd(tester, 'Far down');
  });

  testWidgets('a page without headings says so', (tester) async {
    await _pump(tester, jsonEncode(doc([p('Just words')])));
    await _outline(tester);
    expect(find.text('No headings'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('Menu'), findsNothing);
  });

  testWidgets('the keyboard moves through the headings and Enter jumps', (tester) async {
    await _pump(tester, _abc);
    await _outline(tester);
    // The first heading has focus as it opens.
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    _expectCaretAtEnd(tester, 'C');
  });

  testWidgets('on a phone it opens as a sheet and jumps the same', (tester) async {
    await _pump(tester, _abc, size: const Size(390, 844));
    await _outline(tester);
    expect(tester.getBottomLeft(_inMenu('A')).dy, greaterThan(844 / 2));
    await tester.tap(_inMenu('B'));
    await tester.pumpAndSettle();
    _expectCaretAtEnd(tester, 'B');
    expect(tester.takeException(), isNull);
  });

  testWidgets('a row menu of a page that is not open has no outline', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.bySemanticsLabel('Options for Reading list'));
    await tester.pumpAndSettle();
    expect(find.text('Outline…'), findsNothing);
  });
}
