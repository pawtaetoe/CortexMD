// The editor's block keys (Ctrl+Alt+0–6, Ctrl+Shift+7/8/9, Ctrl+Shift+B, Ctrl+Alt+C), ⌘ in
// place of Ctrl on macOS with labels to match, and page links opened in a new tab by a
// middle-click or Ctrl+click.
import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/blocks.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/block_handle.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

// Presses `key` with the modifiers in `held`, in order.
Future<void> _chord(
  WidgetTester tester,
  List<LogicalKeyboardKey> held,
  LogicalKeyboardKey key,
) async {
  for (final modifier in held) {
    await tester.sendKeyDownEvent(modifier);
  }
  await tester.sendKeyEvent(key);
  for (final modifier in held.reversed) {
    await tester.sendKeyUpEvent(modifier);
  }
  await tester.pump();
}

const _ctrl = LogicalKeyboardKey.controlLeft;
const _alt = LogicalKeyboardKey.altLeft;
const _shift = LogicalKeyboardKey.shiftLeft;
const _meta = LogicalKeyboardKey.metaLeft;

BlockType _typeOf(EditorController editor, int index) => blockTypeOf(editor.document, index);

void main() {
  group('block keys', () {
    final cases = <String, (List<LogicalKeyboardKey>, LogicalKeyboardKey, BlockType)>{
      'Ctrl+Alt+1': ([_ctrl, _alt], LogicalKeyboardKey.digit1, BlockType.heading1),
      'Ctrl+Alt+2': ([_ctrl, _alt], LogicalKeyboardKey.digit2, BlockType.heading2),
      'Ctrl+Alt+3': ([_ctrl, _alt], LogicalKeyboardKey.digit3, BlockType.heading3),
      'Ctrl+Alt+4': ([_ctrl, _alt], LogicalKeyboardKey.digit4, BlockType.heading4),
      'Ctrl+Alt+5': ([_ctrl, _alt], LogicalKeyboardKey.digit5, BlockType.heading5),
      'Ctrl+Alt+6': ([_ctrl, _alt], LogicalKeyboardKey.digit6, BlockType.heading6),
      'Ctrl+Shift+7': ([_ctrl, _shift], LogicalKeyboardKey.digit7, BlockType.orderedList),
      'Ctrl+Shift+8': ([_ctrl, _shift], LogicalKeyboardKey.digit8, BlockType.bulletList),
      'Ctrl+Shift+9': ([_ctrl, _shift], LogicalKeyboardKey.digit9, BlockType.taskList),
      'Ctrl+Shift+B': ([_ctrl, _shift], LogicalKeyboardKey.keyB, BlockType.quote),
      'Ctrl+Alt+C': ([_ctrl, _alt], LogicalKeyboardKey.keyC, BlockType.code),
    };
    for (final MapEntry(key: name, value: (held, key, type)) in cases.entries) {
      testWidgets('$name turns a paragraph into ${type.name}, and again back into text', (
        tester,
      ) async {
        final (editor, _) = await openPage(tester, doc([p('dt')]));
        await caret(tester, editor, 0, 1);

        await _chord(tester, held, key);
        expect(_typeOf(editor, 0), type);
        expect(editor.lineAt(0).text, 'dt');

        await _chord(tester, held, key);
        expect(_typeOf(editor, 0), BlockType.text);
      });
    }

    testWidgets('Ctrl+Alt+0 turns a heading into text', (tester) async {
      final (editor, _) = await openPage(
        tester,
        doc([
          node('heading', [text('dt')], {'level': 2}),
        ]),
      );
      await caret(tester, editor, 0, 0);

      await _chord(tester, [_ctrl, _alt], LogicalKeyboardKey.digit0);

      expect(bodyOf(editor), doc([p('dt')]));
    });

    testWidgets('Ctrl+Alt+5 saves a level 5 heading', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('dt')]));
      await caret(tester, editor, 0, 0);

      await _chord(tester, [_ctrl, _alt], LogicalKeyboardKey.digit5);

      expect(
        bodyOf(editor),
        doc([
          node('heading', [text('dt')], {'level': 5}),
        ]),
      );
    });

    testWidgets('Ctrl+Alt+7 changes nothing', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('dt')]));
      await caret(tester, editor, 0, 0);

      await _chord(tester, [_ctrl, _alt], LogicalKeyboardKey.digit7);

      expect(bodyOf(editor), doc([p('dt')]));
    });

    testWidgets('a block key is one undo step, keeping the caret', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('dt')]));
      await caret(tester, editor, 0, 1);

      await _chord(tester, [_ctrl, _alt], LogicalKeyboardKey.digit1);
      expect(editor.selection!.extent.offset, 1);
      await press(tester, LogicalKeyboardKey.keyZ, control: true);

      expect(bodyOf(editor), doc([p('dt')]));
    });

    testWidgets('a block key rebuilds only its own line', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('alpha'), p('beta'), p('gamma')]));
      await caret(tester, editor, 1, 0);

      final counts = BuildCounts()..start();
      await _chord(tester, [_ctrl, _alt], LogicalKeyboardKey.digit1);
      await tester.pumpAndSettle();
      counts.stop();

      expect(_typeOf(editor, 1), BlockType.heading1);
      expect(counts.of(LineBody), 1);
      expect(counts.of(LineRow), 0);
      expect(counts.of(PageBody), 0);
    });
  });

  group('⌘ on macOS', () {
    testWidgets('⌘ takes the block keys and Ctrl doesn\'t', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
      try {
        final (editor, _) = await openPage(tester, doc([p('dt')]));
        await caret(tester, editor, 0, 0);

        await _chord(tester, [_ctrl, _alt], LogicalKeyboardKey.digit1);
        expect(_typeOf(editor, 0), BlockType.text);

        await _chord(tester, [_meta, _alt], LogicalKeyboardKey.digit1);
        expect(_typeOf(editor, 0), BlockType.heading1);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });

    testWidgets('⌘Z undoes, and Ctrl+Z doesn\'t', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
      try {
        final (editor, _) = await openPage(tester, doc([p('dt')]));
        await caret(tester, editor, 0, 0);
        await _chord(tester, [_meta, _alt], LogicalKeyboardKey.digit2);

        await _chord(tester, [_ctrl], LogicalKeyboardKey.keyZ);
        expect(_typeOf(editor, 0), BlockType.heading2);

        await _chord(tester, [_meta], LogicalKeyboardKey.keyZ);
        expect(_typeOf(editor, 0), BlockType.text);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });

    testWidgets('the toolbar and block menu say ⌘', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
      try {
        final (editor, _) = await openPage(tester, doc([p('alpha beta')]));
        final id = editor.idAt(0);
        editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
        await tester.pumpAndSettle();

        expect(find.byTooltip('Bold (⌘B)'), findsOneWidget);
        expect(find.byTooltip('Strikethrough (⌘⇧S)'), findsOneWidget);
        expect(find.byTooltip('Link (⌘K)'), findsOneWidget);
        expect(find.byTooltip('Math (⌘⇧M)'), findsOneWidget);

        // A computer's handle shows, and takes the pointer, while the row is hovered.
        editor.hoveredLine.value = id;
        await tester.pumpAndSettle();
        await tester.tap(find.byType(BlockHandle).first);
        await tester.pumpAndSettle();

        expect(find.text('⌘D'), findsOneWidget);
        expect(find.text('⌘⇧↑'), findsOneWidget);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });

    testWidgets('elsewhere they say Ctrl', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('alpha beta')]));
      final id = editor.idAt(0);
      editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
      await tester.pumpAndSettle();

      expect(find.byTooltip('Bold (Ctrl+B)'), findsOneWidget);

      await tester.tap(find.byType(BlockHandle).first);
      await tester.pumpAndSettle();

      expect(find.text('Ctrl+D'), findsOneWidget);
      expect(find.text('Ctrl+Shift+↓'), findsOneWidget);
    });
  });

  group('a page link', () {
    final linked = doc([
      node('paragraph', [
        {
          'type': 'wikilink',
          'attrs': {'target': 'Reading list', 'alias': null},
        },
      ]),
    ]);

    List<TabTarget> tabs(WidgetTester tester) => [
      for (final tab in shellWorkspace(tester).tabs.tabs.value) tab.target.value,
    ];

    const journal = PageTarget('Journal.md', 'Journal');
    const reading = PageTarget('Reading list.md', 'Reading list');

    testWidgets('opens in a tab behind on a middle-click', (tester) async {
      await openPage(tester, linked);

      await tester.tap(find.text('Reading list').last, buttons: kMiddleMouseButton);
      await tester.pumpAndSettle();

      expect(tabs(tester), [journal, reading]);
      expect(shellWorkspace(tester).tabs.current.value, journal);
    });

    testWidgets('opens in a tab behind with Ctrl held', (tester) async {
      await openPage(tester, linked);

      await tester.sendKeyDownEvent(_ctrl);
      await tester.tap(find.text('Reading list').last);
      await tester.sendKeyUpEvent(_ctrl);
      await tester.pumpAndSettle();

      expect(tabs(tester), [journal, reading]);
      expect(shellWorkspace(tester).tabs.current.value, journal);
    });

    testWidgets('opens in front with Ctrl and Shift', (tester) async {
      await openPage(tester, linked);

      await tester.sendKeyDownEvent(_ctrl);
      await tester.sendKeyDownEvent(_shift);
      await tester.tap(find.text('Reading list').last);
      await tester.sendKeyUpEvent(_shift);
      await tester.sendKeyUpEvent(_ctrl);
      await tester.pumpAndSettle();

      expect(tabs(tester), [journal, reading]);
      expect(shellWorkspace(tester).tabs.current.value, reading);
    });
  });
}
