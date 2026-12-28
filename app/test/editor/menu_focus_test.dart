// The editor's floating menus by keyboard: Ctrl+/ gives its menu the arrows and the focus and
// closing it gives them back, and every menu shows and says the entry the arrows move to.
import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/block_handle.dart';
import 'package:cortexmd/src/editor/widgets/editor_overlay.dart';
import 'package:cortexmd/src/editor/widgets/floating_menu.dart';
import 'package:cortexmd/src/ui/kit/chosen_row.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

Future<void> _openBlockMenu(WidgetTester tester, EditorController editor) async {
  await caret(tester, editor, 1, 2);
  tester.takeAnnouncements();
  await press(tester, LogicalKeyboardKey.slash, control: true);
  await tester.pumpAndSettle();
  expect(find.byType(KeyboardMenu), findsOneWidget);
}

// The highlighted entry's words.
String _lit(WidgetTester tester) => tester
    .widget<Text>(
      find
          .descendant(
            of: find.byWidgetPredicate((widget) => widget is ChosenBar && widget.chosen),
            matching: find.byType(Text),
          )
          .first,
    )
    .data!;

List<String> _said(WidgetTester tester) => [
  for (final said in tester.takeAnnouncements()) said.message,
];

void _expectLitShown(WidgetTester tester) {
  final list = tester.getRect(
    find.descendant(of: find.byType(MenuList), matching: find.byType(Scrollable)),
  );
  final lit = tester.getRect(
    find.byWidgetPredicate((widget) => widget is ChosenBar && widget.chosen),
  );
  expect(lit.top, greaterThanOrEqualTo(list.top), reason: _lit(tester));
  expect(lit.bottom, lessThanOrEqualTo(list.bottom), reason: _lit(tester));
}

void main() {
  final page = doc([p('one'), p('two'), p('three')]);

  group('Ctrl+/', () {
    testDesktop('opens a menu that the arrows move in, not the caret', (tester) async {
      final (editor, _) = await openPage(tester, page);
      await _openBlockMenu(tester, editor);
      expect(_lit(tester), 'Turn into');
      final caret = editor.selection;

      await press(tester, LogicalKeyboardKey.arrowDown);
      expect(_lit(tester), 'Turn into page');
      await press(tester, LogicalKeyboardKey.arrowUp);
      await press(tester, LogicalKeyboardKey.arrowUp);
      expect(_lit(tester), 'Delete');
      expect(editor.selection, caret);
    });

    testDesktop('then Enter runs the entry, and the line has the focus again', (tester) async {
      final (editor, _) = await openPage(tester, page);
      await _openBlockMenu(tester, editor);
      while (_lit(tester) != 'Move up') {
        await press(tester, LogicalKeyboardKey.arrowDown);
      }
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(find.byType(KeyboardMenu), findsNothing);
      expect([for (var at = 0; at < 3; at++) editor.lineAt(at).text], ['two', 'one', 'three']);
      expect(editor.handleOf(editor.idAt(0))!.focusNode!.hasPrimaryFocus, isTrue);
    });

    testDesktop('then Escape gives the caret back where it was, to type on', (tester) async {
      final (editor, _) = await openPage(tester, page);
      await _openBlockMenu(tester, editor);
      await press(tester, LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byType(KeyboardMenu), findsNothing);
      expect(editor.selection, DocSelection.collapsed(DocPosition(editor.idAt(1), 2)));
      await typeAsPlatform(tester, 'X');
      expect(editor.lineAt(1).text, 'twXo');
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
    });

    testDesktop('then Turn into opens the next menu with the arrows in it', (tester) async {
      final (editor, _) = await openPage(tester, page);
      await _openBlockMenu(tester, editor);
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(_lit(tester), 'Text');
      await press(tester, LogicalKeyboardKey.arrowDown);
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(editor.lineAt(1).level, 1);
      expect(editor.handleOf(editor.idAt(1))!.focusNode!.hasPrimaryFocus, isTrue);
    });

    testDesktop('says the first entry, then each one the arrows move to', (tester) async {
      final semantics = tester.ensureSemantics();
      final (editor, _) = await openPage(tester, page);
      await _openBlockMenu(tester, editor);
      await press(tester, LogicalKeyboardKey.arrowDown);
      await press(tester, LogicalKeyboardKey.arrowDown);
      expect(_said(tester), ['Turn into, 1 of 8', 'Turn into page, 2 of 8', 'Move to…, 3 of 8']);
      expect(find.bySemanticsLabel('Menu'), findsOneWidget);
      semantics.dispose();
    });
  });

  testWidgets('a menu opened by a tap leaves the keyboard on the line', (tester) async {
    final (editor, _) = await openPage(tester, page);
    await caret(tester, editor, 1, 2);
    await tester.tap(find.byType(BlockHandle).at(1));
    await tester.pumpAndSettle();
    expect(find.byType(KeyboardMenu), findsOneWidget);
    expect(editor.handleOf(editor.idAt(1))!.focusNode!.hasPrimaryFocus, isTrue);
    expect(tester.testTextInput.isVisible, isTrue);
  });

  group('the slash menu', () {
    Future<EditorController> open(WidgetTester tester) async {
      final (editor, _) = await openPage(tester, doc([p('')]));
      await caret(tester, editor, 0, 0);
      tester.takeAnnouncements();
      await typeAsPlatform(tester, '/');
      await tester.pumpAndSettle();
      expect(find.byType(SlashMenuCard), findsOneWidget);
      return editor;
    }

    testDesktop('keeps the entry the arrows move to in sight, round both ends', (tester) async {
      final editor = await open(tester);
      final count = editor.inlineMenu.value!.count;
      for (var at = 0; at <= count; at++) {
        await press(tester, LogicalKeyboardKey.arrowDown);
        await tester.pumpAndSettle();
        _expectLitShown(tester);
      }
      for (var at = 0; at < 2; at++) {
        await press(tester, LogicalKeyboardKey.arrowUp);
        await tester.pumpAndSettle();
        _expectLitShown(tester);
      }
    });

    testDesktop('leaves the arrows their entry as rows pass under a resting mouse', (tester) async {
      final editor = await open(tester);
      final menu = editor.inlineMenu.value!;
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      addTearDown(mouse.removePointer);
      await mouse.moveTo(tester.getCenter(find.text(menu.items[4].label)));
      await tester.pumpAndSettle();
      for (var at = 5; at < menu.count; at++) {
        await press(tester, LogicalKeyboardKey.arrowDown);
        await tester.pumpAndSettle();
        expect(_lit(tester), menu.items[at].label);
      }
    });

    testDesktop('says the entry the arrows move to; typing and the pointer say nothing', (
      tester,
    ) async {
      final editor = await open(tester);
      final menu = editor.inlineMenu.value!;
      await press(tester, LogicalKeyboardKey.arrowDown);
      await press(tester, LogicalKeyboardKey.arrowDown);
      expect(_said(tester), [
        '${menu.items[1].label}, 2 of ${menu.count}',
        '${menu.items[2].label}, 3 of ${menu.count}',
      ]);

      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      addTearDown(mouse.removePointer);
      await mouse.moveTo(tester.getCenter(find.text(menu.items[4].label)));
      await tester.pumpAndSettle();
      expect(_lit(tester), menu.items[4].label);
      expect(_said(tester), isEmpty);

      await typeInto(tester, '/head', 5);
      await tester.pumpAndSettle();
      expect(_lit(tester), 'Heading 1');
      expect(_said(tester), isEmpty);
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
    });
  });
}
