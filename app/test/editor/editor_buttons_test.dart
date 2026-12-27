// The editor's buttons and handles on touch and with a keyboard: what takes Tab and Enter,
// the hit areas, what a hidden control lets through, the formatting keys, and the save
// line's room.
import 'package:cortexmd/src/editor/inline_menu.dart';
import 'package:cortexmd/src/editor/model/inline.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/note_saver.dart';
import 'package:cortexmd/src/editor/widgets/block_handle.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/floating_menu.dart';
import 'package:cortexmd/src/editor/widgets/inline_look.dart';
import 'package:cortexmd/src/editor/widgets/keyboard_bar.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/table_block.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/motion.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

Map<String, Object?> _table() => {
  'type': 'table',
  'content': [
    for (final (kind, cells) in [
      ('tableHeader', ['A', 'B']),
      ('tableCell', ['1', '2']),
    ])
      {
        'type': 'tableRow',
        'content': [
          for (final cell in cells)
            {
              'type': kind,
              'content': [p(cell)],
            },
        ],
      },
  ],
};

Map<String, Object?> _tableIn(Map<String, Object?> body) =>
    ((body['content'] as List).firstWhere((node) => (node as Map)['type'] == 'table') as Map)
        .cast<String, Object?>();

const _addRow = 'Add a row. Drag to add several.';
const _addColumn = 'Add a column. Drag to add several.';

// A computer: its pointer hovers, and a control that shows on hover starts hidden.
Future<void> _asDesktop(Future<void> Function() body) async {
  debugDefaultTargetPlatformOverride = TargetPlatform.linux;
  try {
    await body();
  } finally {
    debugDefaultTargetPlatformOverride = null;
  }
}

// Steps the focus on as Tab does until it rests in the Pressable named `label`.
Future<bool> _tabTo(WidgetTester tester, String label) async {
  for (var step = 0; step < 400; step++) {
    (FocusManager.instance.primaryFocus ?? FocusManager.instance.rootScope).nextFocus();
    await tester.pump();
    final inside = FocusManager.instance.primaryFocus?.context;
    if (inside?.findAncestorWidgetOfExactType<Pressable>()?.label == label) return true;
  }
  return false;
}

Finder _bar({required bool vertical}) =>
    find.byWidgetPredicate((widget) => widget is AddLinesBar && widget.vertical == vertical);

double _opacityOf(WidgetTester tester, Finder bar) => tester
    .widget<AnimatedOpacity>(find.descendant(of: bar, matching: find.byType(AnimatedOpacity)))
    .opacity;

double _scrolled(WidgetTester tester) => tester
    .state<ScrollableState>(
      find.descendant(of: find.byType(EditorView), matching: find.byType(Scrollable)).first,
    )
    .position
    .pixels;

void main() {
  group('Tab and Enter', () {
    testWidgets('reach a table’s add-row bar, which adds a row', (tester) async {
      final (editor, _) = await openPage(tester, doc([_table()]));
      FocusManager.instance.primaryFocus?.unfocus();

      expect(await _tabTo(tester, _addRow), isTrue);
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect((_tableIn(bodyOf(editor))['content'] as List), hasLength(3));
    });

    testWidgets('reach a page link, which opens its page', (tester) async {
      await openPage(
        tester,
        doc([
          node('paragraph', [
            {
              'type': 'wikilink',
              'attrs': {'target': 'Reading list', 'alias': null},
            },
          ]),
        ]),
      );
      FocusManager.instance.primaryFocus?.unfocus();

      expect(await _tabTo(tester, 'Page Reading list'), isTrue);
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      final target = shellWorkspace(tester).tabs.current.value;
      expect(target, isA<PageTarget>());
      expect((target as PageTarget).path, 'Reading list.md');
    });

    testWidgets('pass over a link no app opens, which looks like plain text', (tester) async {
      await openPage(
        tester,
        doc([
          node('paragraph', [
            text('[a](obsidian://b)', ['plainLink']),
          ]),
        ]),
      );
      final line = find.text('[a](obsidian://b)', findRichText: true);
      final context = tester.element(find.byType(LineRow).first);
      const look = NoteInlineLook();
      final target = shellWorkspace(tester).tabs.current.value;

      expect(line, findsOneWidget);
      expect(look.markStyle(context, const [Mark('plainLink')]), look.markStyle(context, const []));
      await tester.tap(line);
      await tester.pumpAndSettle();
      expect(shellWorkspace(tester).tabs.current.value, same(target));
    });

    testWidgets('leave a block menu’s rows to its own arrows', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('one'), p('two')]));
      await tester.tap(find.byType(BlockHandle).first);
      await tester.pumpAndSettle();
      expect(find.byType(KeyboardMenu), findsOneWidget);

      // The rows are buttons for a screen reader to press, but not stops for Tab.
      final row = tester.getSemantics(
        find.descendant(
          of: find.byType(KeyboardMenu),
          matching: find.bySemanticsLabel('Duplicate'),
        ),
      );
      expect(row, isSemantics(isButton: true, hasTapAction: true, hasEnabledState: true));
      expect(await _tabTo(tester, 'Duplicate'), isFalse);

      tester.semantics.tap(find.semantics.byLabel('Duplicate'));
      await tester.pumpAndSettle();
      expect(editor.lineCount, 3);
    });
  });

  group('hit areas', () {
    testWidgets('on a touch screen the table’s add bars show, a finger wide', (tester) async {
      await openPage(tester, doc([_table()]));

      for (final vertical in [true, false]) {
        expect(_opacityOf(tester, _bar(vertical: vertical)), 1);
      }
      final size = tester.getSize(find.bySemanticsLabel(_addRow));
      expect(size.height, greaterThanOrEqualTo(48));
      expect(tester.getSize(find.bySemanticsLabel(_addColumn)).width, greaterThanOrEqualTo(48));
    });

    testWidgets('on a computer they show under the pointer, and hold at least 24 px', (
      tester,
    ) async {
      await _asDesktop(() async {
        await openPage(tester, doc([_table()]));

        expect(_opacityOf(tester, _bar(vertical: false)), 0);
        final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
        await mouse.addPointer(location: tester.getCenter(find.byType(TableBlock)));
        await tester.pumpAndSettle();
        expect(_opacityOf(tester, _bar(vertical: false)), 1);
        final height = tester.getSize(_bar(vertical: false)).height;
        expect(height, inInclusiveRange(24, 47));
        await mouse.removePointer();
      });
    });

    testWidgets('a block menu’s rows are a finger tall on touch', (tester) async {
      await openPage(tester, doc([p('one')]));
      await tester.tap(find.byType(BlockHandle).first);
      await tester.pumpAndSettle();
      final height = tester
          .getSize(find.ancestor(of: find.text('Duplicate'), matching: find.byType(Pressable)))
          .height;
      expect(height, greaterThanOrEqualTo(48));
    });

    testWidgets('a block menu’s rows on a computer are compact', (tester) async {
      await _asDesktop(() async {
        final (editor, _) = await openPage(tester, doc([p('one')]));
        editor.hoveredLine.value = editor.idAt(0);
        await tester.pumpAndSettle();
        await tester.tap(find.byType(BlockHandle).first);
        await tester.pumpAndSettle();
        final height = tester
            .getSize(find.ancestor(of: find.text('Duplicate'), matching: find.byType(Pressable)))
            .height;
        expect(height, inInclusiveRange(24, 47));
      });
    });
  });

  group('the block handle', () {
    final lines = doc([for (var line = 0; line < 80; line++) p('line $line')]);

    testWidgets('on a computer a hidden one lets a drag in the gutter scroll the page', (
      tester,
    ) async {
      await _asDesktop(() async {
        await openPage(tester, lines);
        final gutter = tester.getCenter(find.byType(BlockHandle).at(3));

        await tester.dragFrom(gutter, const Offset(0, -200));
        await tester.pumpAndSettle();

        expect(_scrolled(tester), greaterThan(0));
      });
    });

    testWidgets(
      'on touch it shows, takes a drag that starts on it, and leaves the rest to scroll',
      (tester) async {
        final (editor, _) = await openPage(tester, lines);
        expect(
          tester
              .widget<AnimatedOpacity>(
                find.descendant(
                  of: find.byType(BlockHandle).first,
                  matching: find.byType(AnimatedOpacity),
                ),
              )
              .opacity,
          1,
        );

        await tester.dragFrom(
          tester.getCenter(find.byType(BlockHandle).at(3)),
          const Offset(0, -200),
        );
        await tester.pumpAndSettle();
        expect(_scrolled(tester), 0, reason: 'the handle took the drag');
        expect(editor.lineCount, 80);

        await tester.dragFrom(tester.getCenter(find.text('line 5')), const Offset(0, -200));
        await tester.pumpAndSettle();
        expect(_scrolled(tester), greaterThan(0));
      },
    );
  });

  group('keys', () {
    final alpha = doc([p('alpha beta')]);

    testWidgets('Ctrl+K links the selection', (tester) async {
      final (editor, _) = await openPage(tester, alpha);
      final id = editor.idAt(0);
      editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
      await tester.pumpAndSettle();

      await press(tester, LogicalKeyboardKey.keyK, control: true);
      await tester.pumpAndSettle();

      expect(editor.panel.value, isA<LinkPanel>());
      expect(find.byType(CommandPalette), findsNothing);
    });

    testWidgets('Ctrl+K with nothing selected goes on to the command palette', (tester) async {
      final (editor, _) = await openPage(tester, alpha);
      await caret(tester, editor, 0, 2);

      await press(tester, LogicalKeyboardKey.keyK, control: true);
      await tester.pumpAndSettle();

      expect(editor.panel.value, isNull);
      expect(find.byType(CommandPalette), findsOneWidget);
    });

    testWidgets('Ctrl+Shift+M makes the selection inline math, and does nothing without one', (
      tester,
    ) async {
      final (editor, _) = await openPage(tester, alpha);
      await caret(tester, editor, 0, 2);
      await press(tester, LogicalKeyboardKey.keyM, control: true, shift: true);
      expect(bodyOf(editor), alpha);

      final id = editor.idAt(0);
      editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
      await tester.pumpAndSettle();
      await press(tester, LogicalKeyboardKey.keyM, control: true, shift: true);

      final content = ((bodyOf(editor)['content'] as List).first as Map)['content'] as List;
      expect((content.first as Map)['type'], 'inlineMath');
      expect(((content.first as Map)['attrs'] as Map)['latex'], 'alpha');
    });

    testWidgets('the toolbar’s Link and Math say their keys', (tester) async {
      final (editor, _) = await openPage(tester, alpha);
      final id = editor.idAt(0);
      editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
      await tester.pumpAndSettle();

      expect(find.byTooltip('Link (Ctrl+K)'), findsOneWidget);
      expect(find.byTooltip('Math (Ctrl+Shift+M)'), findsOneWidget);
    });
  });

  group('the save line', () {
    testWidgets('on a touch tablet the page starts below the page tools’ row', (tester) async {
      await openPage(tester, doc([p('one')]));
      final tools = tester.getRect(find.bySemanticsLabel('Page menu'));
      expect(tools.height, 48);
      expect(tester.getTopLeft(find.byType(SaveLine)).dy, greaterThanOrEqualTo(tools.bottom));
    });

    testWidgets('on a computer it stays at the page’s usual top', (tester) async {
      await _asDesktop(() async {
        await openPage(tester, doc([p('one')]));
        final tools = tester.getRect(find.bySemanticsLabel('Page menu'));
        expect(tools.height, lessThan(48));
        final page = tester.getTopLeft(find.byType(EditorView)).dy;
        expect(tester.getTopLeft(find.byType(SaveLine)).dy - page, 36);
      });
    });

    testWidgets('stays one line at a text scale of 2.0', (tester) async {
      final saving = ValueNotifier<SaveState>(const SaveDone(merged: true));
      await tester.pumpWidget(
        MaterialApp(
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context).copyWith(textScaler: const TextScaler.linear(2)),
            child: child!,
          ),
          home: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(width: 280, child: SaveLine(saving: saving)),
          ),
        ),
      );

      expect(tester.takeException(), isNull);
      expect(tester.getSize(find.byType(SaveLine)).height, 40);
      // The notice above the view says a failed save, and the line keeps its room.
      saving.value = const SaveFailed('The disk is full.');
      await tester.pump();
      expect(find.textContaining('The disk is full.'), findsNothing);
      expect(tester.getSize(find.byType(SaveLine)).height, 40);
    });
  });

  group('the keyboard bar', () {
    testWidgets('names a button on a long press', (tester) async {
      await pumpShell(tester, size: const Size(390, 844));
      await tester.tap(find.text('Journal'));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(LineRow).first);
      await tester.pumpAndSettle();
      expect(find.byType(KeyboardBarRow), findsOneWidget);

      final tips = tester.widgetList<Tooltip>(
        find.descendant(of: find.byType(KeyboardBarRow), matching: find.byType(Tooltip)),
      );
      expect(tips, isNotEmpty);
      expect(tips.every((tip) => tip.triggerMode == TooltipTriggerMode.longPress), isTrue);

      expect(find.text('Bold'), findsNothing);
      await tester.longPress(find.byIcon(Icons.format_bold));
      await tester.pumpAndSettle();
      expect(find.text('Bold'), findsOneWidget);
    });
  });

  group('reduced motion', () {
    testWidgets('colourFor is a colour change, and instant when the system asks for less', (
      tester,
    ) async {
      late Duration shown;
      Widget probe({required bool reduced}) => MediaQuery(
        data: MediaQueryData(disableAnimations: reduced),
        child: Builder(
          builder: (context) {
            shown = Motion.colourFor(context);
            return const SizedBox.shrink();
          },
        ),
      );

      await tester.pumpWidget(probe(reduced: false));
      expect(shown, Motion.colour);
      await tester.pumpWidget(probe(reduced: true));
      expect(shown, Duration.zero);
    });

    testWidgets('the handle and the + bars stop fading', (tester) async {
      tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
        disableAnimations: true,
      );
      addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
      await openPage(tester, doc([_table()]));

      for (final fade in [
        find.descendant(of: find.byType(BlockHandle).first, matching: find.byType(AnimatedOpacity)),
        find.descendant(of: _bar(vertical: true), matching: find.byType(AnimatedOpacity)),
      ]) {
        expect(tester.widget<AnimatedOpacity>(fade).duration, Duration.zero);
      }
    });
  });
}
