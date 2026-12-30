// F6 and Shift+F6 go round the window's areas and the newest notice, each where the reader left
// it, and never behind a dialog, menu or palette.
import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/ui/history/history_sheet.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/notice_layer.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/shell_harness.dart';
import 'support/tiptap.dart';

FocusNode get _focus => FocusManager.instance.primaryFocus!;

bool _within<T extends Widget>() => _focus.context!.findAncestorWidgetOfExactType<T>() != null;

String get _area => _within<NoticeLayer>()
    ? 'notice'
    : _within<Sidebar>()
    ? 'sidebar'
    : _within<TabStrip>()
    ? 'tabs'
    : _within<HistorySheet>()
    ? 'history'
    : _within<LineRow>()
    ? 'text'
    : _within<MainArea>()
    ? 'view'
    : 'none';

Future<void> _f6(WidgetTester tester, {bool back = false}) async {
  await press(tester, LogicalKeyboardKey.f6, shift: back);
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

Future<List<String>> _round(WidgetTester tester, int steps, {bool back = false}) async {
  final areas = <String>[];
  for (var at = 0; at < steps; at++) {
    await _f6(tester, back: back);
    areas.add(_area);
  }
  return areas;
}

final _lines = doc([p('First line.'), p('Second line.'), p('Third line.')]);

void main() {
  group('F6 through the areas', () {
    testDesktop('goes round and back, first into the text', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      await caret(tester, editor, 1, 3);
      expect(await _round(tester, 3), ['sidebar', 'tabs', 'text']);
      expect(await _round(tester, 3, back: true), ['tabs', 'sidebar', 'text']);
    });

    testDesktop('starts at the first line of a page not visited yet', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      Focus.of(tester.element(find.text('Bin'))).requestFocus();
      await tester.pump();
      expect(await _round(tester, 2), ['tabs', 'text']);
      expect(editor.selection, isNotNull);
      expect(editor.selection!.extent.line, editor.document[0].id);
    });

    testDesktop('goes back to the control last used, with its ring', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      final bin = Focus.of(tester.element(find.text('Bin')));
      bin.requestFocus();
      await tester.pump();
      await caret(tester, editor, 0, 0);
      await _f6(tester);
      expect(_focus, bin);
      expect(FocusManager.instance.highlightMode, FocusHighlightMode.traditional);
    });

    testDesktop('passes over a hidden sidebar and takes in History', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      final workspace = shellWorkspace(tester);
      await caret(tester, editor, 0, 0);
      workspace.sidebar.toggleShown();
      await tester.pumpAndSettle();
      expect(await _round(tester, 2), ['tabs', 'text']);
      workspace.openHistory();
      await tester.pumpAndSettle();
      expect(await _round(tester, 3), ['tabs', 'text', 'history']);
    });

    testDesktop('leaves the text as it is and restores the selection', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      final before = [for (var at = 0; at < 3; at++) editor.document[at].text];
      for (final (from, to) in [((0, 2), (0, 5)), ((0, 2), (2, 4)), ((1, 6), (1, 6))]) {
        final selection = DocSelection(
          DocPosition(editor.document[from.$1].id, from.$2),
          DocPosition(editor.document[to.$1].id, to.$2),
        );
        editor.setSelection(selection);
        await tester.pumpAndSettle();
        expect(await _round(tester, 3), ['sidebar', 'tabs', 'text']);
        expect(editor.selection!.base, selection.base);
        expect(editor.selection!.extent, selection.extent);
      }
      expect([for (var at = 0; at < 3; at++) editor.document[at].text], before);
    });

    testDesktop('restores blocks selected with Escape', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      await caret(tester, editor, 1, 2);
      await press(tester, LogicalKeyboardKey.escape);
      await tester.pump();
      await _f6(tester);
      expect(editor.selectingBlocks, isFalse);
      await _f6(tester, back: true);
      expect(editor.selectingBlocks, isTrue);
      expect(_focus, editor.blocksFocus);
    });

    testDesktop('is in the palette with its key, and runs from there', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      await caret(tester, editor, 0, 0);
      shellWorkspace(tester).palette.show();
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField).last, 'next area');
      await tester.pumpAndSettle();
      expect(find.text('F6'), findsOneWidget);
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(_area, 'sidebar');
    });

    testDesktop('names the areas for screen readers', (tester) async {
      final semantics = tester.ensureSemantics();
      await openPage(tester, _lines);
      for (final name in ['Sidebar', 'Tabs', 'Main view']) {
        expect(find.semantics.byLabel(name), findsOne, reason: name);
      }
      semantics.dispose();
    });
  });

  group('F6 to a notice', () {
    for (final key in [LogicalKeyboardKey.enter, LogicalKeyboardKey.space]) {
      testDesktop('${key.keyLabel} runs its button and the caret comes back', (tester) async {
        final (editor, _) = await openPage(tester, _lines);
        final notices = shellWorkspace(tester).notices;
        await caret(tester, editor, 1, 3);
        final caretBefore = editor.selection!.extent;
        var undone = 0;
        notices.say('Moved', actionLabel: 'Undo', action: () async => undone++);
        notices.say('Saved');
        await tester.pump();
        expect(_area, 'text', reason: 'a new notice leaves the focus alone');
        await _f6(tester, back: true);
        await _f6(tester, back: true);
        await _f6(tester, back: true);
        expect(_area, 'notice');
        expect(_focus.context!.findAncestorWidgetOfExactType<Pressable>()!.label, isNull);
        await tester.pump(const Duration(seconds: 30));
        for (var at = 0; at < 4; at++) {
          notices.say('Another $at');
        }
        await tester.pump();
        expect(find.text('Moved'), findsOneWidget);
        expect(_area, 'notice');
        await press(tester, key);
        await tester.pumpAndSettle();
        expect(undone, 1);
        expect(find.text('Moved'), findsNothing);
        expect(_area, 'sidebar', reason: 'where the focus was before the notice');
        await _f6(tester, back: true);
        await tester.pump(const Duration(seconds: 10));
        await _f6(tester, back: true);
        expect(editor.selection!.extent, caretBefore);
      });
    }

    testDesktop('dismissed, it gives selected blocks back', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      await caret(tester, editor, 1, 2);
      await press(tester, LogicalKeyboardKey.escape);
      shellWorkspace(tester).notices.error('No room');
      await tester.pump();
      await _f6(tester);
      expect(_area, 'notice');
      await press(tester, LogicalKeyboardKey.space);
      await tester.pumpAndSettle();
      expect(find.text('No room'), findsNothing);
      expect(editor.selectingBlocks, isTrue);
      expect(_focus, editor.blocksFocus);
    });

    testDesktop('dismissed, it gives the caret back', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      final notices = shellWorkspace(tester).notices;
      await caret(tester, editor, 1, 3);
      final before = editor.selection!.extent;
      notices.error('No room');
      await tester.pump();
      await _f6(tester);
      expect(_area, 'notice');
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(find.text('No room'), findsNothing);
      expect(_area, 'text');
      expect(editor.selection!.extent, before);
    });
  });

  group('F6 stays off what is behind', () {
    testDesktop('a dialog, but goes to the notice above it and back', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      await caret(tester, editor, 0, 0);
      final field = FocusNode();
      addTearDown(field.dispose);
      showPanel<void>(
        tester.element(find.byType(MainArea)),
        (_) => PanelCard(
          label: 'Form',
          child: TextField(focusNode: field, autofocus: true),
        ),
      );
      await tester.pumpAndSettle();
      expect(field.hasFocus, isTrue);
      for (final back in [false, true]) {
        await _f6(tester, back: back);
        expect(field.hasFocus, isTrue, reason: 'back: $back');
      }
      shellWorkspace(tester).notices.error('Not saved');
      await tester.pump();
      await _f6(tester);
      expect(_area, 'notice');
      await _f6(tester);
      expect(field.hasFocus, isTrue);
      await _f6(tester);
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(field.hasFocus, isTrue);
    });

    testDesktop('the palette', (tester) async {
      final (editor, _) = await openPage(tester, _lines);
      await caret(tester, editor, 0, 0);
      shellWorkspace(tester).palette.show();
      await tester.pumpAndSettle();
      final field = _focus;
      await _f6(tester);
      expect(_focus, field);
    });

    testDesktop('a menu', (tester) async {
      await openPage(tester, _lines);
      Focus.of(tester.element(find.byIcon(AppIcons.more).last)).requestFocus();
      await tester.pump();
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      final entry = _focus;
      expect(ModalRoute.of(entry.context!), isA<RawDialogRoute<Object?>>());
      await _f6(tester);
      expect(_focus, entry);
    });

    testDesktop('the slash menu in the text', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('')]));
      await caret(tester, editor, 0, 0);
      await typeInto(tester, '/', 1);
      await tester.pumpAndSettle();
      expect(editor.inlineMenu.value, isNotNull);
      await _f6(tester);
      expect(_area, 'text');
    });
  });
}
