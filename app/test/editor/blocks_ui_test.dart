// The editor's menus and rich blocks in the page: the slash menu, the formatting
// toolbar, the block menu, toggles, tables, page links, math, Mermaid, code languages and
// the property bar, and how little opening a menu rebuilds.
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/line.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/block_handle.dart';
import 'package:cortexmd/src/editor/widgets/editor_overlay.dart';
import 'package:cortexmd/src/editor/widgets/floating_menu.dart';
import 'package:cortexmd/src/editor/widgets/format_toolbar.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/math_view.dart';
import 'package:cortexmd/src/editor/widgets/table_block.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

Map<String, Object?> wikilink(String target) => {
  'type': 'wikilink',
  'attrs': {'target': target, 'alias': null},
};

void main() {
  group('slash menu', () {
    testWidgets('`/` on an empty line opens it, typing filters it, Enter runs the item', (
      tester,
    ) async {
      final (editor, _) = await openPage(tester, doc([p('')]));
      await caret(tester, editor, 0, 0);

      await typeInto(tester, '/', 1);
      await tester.pumpAndSettle();

      expect(find.byType(SlashMenuCard), findsOneWidget);
      expect(find.text('Heading 1'), findsOneWidget);
      // Just under the caret, past the sidebar.
      final card = tester.getTopLeft(find.byType(SlashMenuCard));
      final at = editor.caretRect()!;
      expect((card.dx - at.left).abs(), lessThan(24));
      expect(card.dy - at.bottom, inInclusiveRange(0, 24));

      await typeInto(tester, '/head', 5);
      await tester.pumpAndSettle();

      expect(find.text('Table'), findsNothing);
      await press(tester, LogicalKeyboardKey.arrowDown);
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(find.byType(SlashMenuCard), findsNothing);
      expect(
        bodyOf(editor),
        doc([
          node('heading', [], {'level': 2})..remove('content'),
        ]),
      );
    });

    testWidgets('`/` in the middle of a word opens nothing, and Esc closes the menu', (
      tester,
    ) async {
      final (editor, _) = await openPage(tester, doc([p('and')]));
      await caret(tester, editor, 0, 3);

      await typeInto(tester, 'and/', 4);
      expect(editor.inlineMenu.value, isNull);

      await typeInto(tester, 'and', 3);
      await typeInto(tester, 'and ', 4);
      await typeInto(tester, 'and /', 5);
      expect(editor.inlineMenu.value, isNotNull);

      await press(tester, LogicalKeyboardKey.escape);
      expect(editor.inlineMenu.value, isNull);
      expect(editor.lineAt(0).text, 'and /');
    });

    testWidgets('a divider goes in after text, with a line to type on below', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('a')]));
      await caret(tester, editor, 0, 1);

      await typeInto(tester, 'a ', 2);
      await typeInto(tester, 'a /', 3);
      await typeInto(tester, 'a /div', 6);
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(
        bodyOf(editor),
        doc([
          p('a '),
          {'type': 'horizontalRule'},
          p(''),
        ]),
      );
      expect(editor.selection!.base.line, editor.idAt(2));
    });
  });

  group('formatting toolbar', () {
    testWidgets('shows over selected text, and Bold bolds it', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('alpha beta')]));
      final id = editor.idAt(0);

      editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
      await tester.pumpAndSettle();

      expect(find.byType(ToolbarCard), findsOneWidget);

      await tester.tap(find.byTooltip('Bold (Ctrl+B)'));
      await tester.pump();

      expect(
        bodyOf(editor),
        doc([
          node('paragraph', [
            text('alpha', ['bold']),
            text(' beta'),
          ]),
        ]),
      );
    });

    testWidgets('Underline sits between Italic and Strikethrough, and toggles', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('alpha beta')]));
      final id = editor.idAt(0);
      editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
      await tester.pumpAndSettle();

      final italic = tester.getCenter(find.byTooltip('Italic (Ctrl+I)')).dx;
      final underline = tester.getCenter(find.byTooltip('Underline (Ctrl+U)')).dx;
      final strike = tester.getCenter(find.byTooltip('Strikethrough (Ctrl+Shift+S)')).dx;
      expect(italic < underline && underline < strike, isTrue);

      await tester.tap(find.byTooltip('Underline (Ctrl+U)'));
      await tester.pump();
      expect(
        bodyOf(editor),
        doc([
          node('paragraph', [
            text('alpha', ['underline']),
            text(' beta'),
          ]),
        ]),
      );

      await tester.tap(find.byTooltip('Underline (Ctrl+U)'));
      await tester.pump();
      expect(bodyOf(editor), doc([p('alpha beta')]));
    });

    testWidgets('a link with a scheme other than http, https or mailto is refused', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('alpha')]));
      final id = editor.idAt(0);
      editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
      await tester.pumpAndSettle();

      await tester.tap(find.byTooltip('Link (Ctrl+K)'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField).last, 'javascript:alert(1)');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();

      expect(bodyOf(editor), doc([p('alpha')]));
      expect(find.textContaining('http'), findsWidgets);
    });

    testWidgets('a collapsed caret shows no toolbar', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('alpha')]));

      await caret(tester, editor, 0, 2);
      await tester.pumpAndSettle();

      expect(find.byType(ToolbarCard), findsNothing);
    });
  });

  group('block menu', () {
    testWidgets('the handle opens it; Duplicate and Delete act on the block', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('one'), p('two')]));

      await tester.tap(find.byType(BlockHandle).first);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Duplicate'));
      await tester.pumpAndSettle();

      expect(bodyOf(editor), doc([p('one'), p('one'), p('two')]));

      await tester.tap(find.byType(BlockHandle).first);
      await tester.pumpAndSettle();
      // A finger's tall rows leave Delete below the menu's fold.
      await tester.scrollUntilVisible(
        find.text('Delete'),
        60,
        scrollable: find.descendant(
          of: find.byType(KeyboardMenu),
          matching: find.byType(Scrollable),
        ),
      );
      await tester.tap(find.text('Delete'));
      await tester.pumpAndSettle();

      expect(bodyOf(editor), doc([p('one'), p('two')]));
    });

    testWidgets('Turn into makes the block a heading', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('one')]));

      await tester.tap(find.byType(BlockHandle).first);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Turn into'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Heading 1'));
      await tester.pumpAndSettle();

      expect(editor.lineAt(0).kind, LineKind.heading);
    });

    testWidgets('Ctrl+Shift+Down moves the block down', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('one'), p('two')]));
      await caret(tester, editor, 0, 1);

      await press(tester, LogicalKeyboardKey.arrowDown, control: true, shift: true);

      expect(bodyOf(editor), doc([p('two'), p('one')]));
    });
  });

  group('toggles', () {
    final toggled = doc([
      {
        'type': 'details',
        'content': [
          {
            'type': 'detailsSummary',
            'content': [text('Summary')],
          },
          {
            'type': 'detailsContent',
            'content': [p('hidden body')],
          },
        ],
      },
    ]);

    testWidgets('a toggle opens and closes from its caret', (tester) async {
      await openPage(tester, toggled);

      expect(find.text('hidden body'), findsNothing);

      await tester.tap(find.bySemanticsLabel('Open toggle'));
      await tester.pumpAndSettle();

      expect(find.text('hidden body'), findsOneWidget);

      await tester.tap(find.bySemanticsLabel('Close toggle'));
      await tester.pumpAndSettle();

      expect(find.text('hidden body'), findsNothing);
    });

    testWidgets('Enter in a closed summary opens it with a new first body line', (tester) async {
      final (editor, _) = await openPage(tester, toggled);
      await caret(tester, editor, 0, 7);

      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(editor.lineAt(1).text, '');
      expect(find.text('hidden body'), findsOneWidget);
    });
  });

  group('tables', () {
    Map<String, Object?> table() => {
      'type': 'table',
      'content': [
        for (final (row, cells) in [
          ('tableHeader', ['A', 'B']),
          ('tableCell', ['1', '2']),
        ])
          {
            'type': 'tableRow',
            'content': [
              for (final cell in cells)
                {
                  'type': row,
                  'content': [p(cell)],
                },
            ],
          },
      ],
    };

    List<String> cells(Map<String, Object?> body) => [
      for (final row in ((body['content'] as List).first as Map)['content'] as List)
        for (final cell in (row as Map)['content'] as List)
          (((cell as Map)['content'] as List).first as Map)['content'] == null
              ? ''
              : ((((cell['content'] as List).first as Map)['content'] as List).first as Map)['text']
                    as String,
    ];

    testWidgets('a clicked cell is edited in place, and Tab moves to the next', (tester) async {
      final (editor, _) = await openPage(tester, doc([table()]));

      await tester.tap(find.text('1'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.descendant(of: find.byType(TableBlock), matching: find.byType(TextField)),
        '10',
      );
      await tester.pump();
      await press(tester, LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.descendant(of: find.byType(TableBlock), matching: find.byType(TextField)),
        '20',
      );
      await tester.pump();

      expect(cells(bodyOf(editor)), ['A', 'B', '10', '20']);
    });

    testWidgets('Tab past the last cell adds a row', (tester) async {
      final (editor, _) = await openPage(tester, doc([table()]));

      await tester.tap(find.text('2'));
      await tester.pumpAndSettle();
      await press(tester, LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();

      expect(cells(bodyOf(editor)), ['A', 'B', '1', '2', '', '']);
    });

    testWidgets('the add-column bar adds a column', (tester) async {
      final (editor, _) = await openPage(tester, doc([table()]));

      await tester.tap(find.bySemanticsLabel('Add a column. Drag to add several.'));
      await tester.pumpAndSettle();

      expect(cells(bodyOf(editor)), ['A', 'B', '', '1', '2', '']);
    });

    testWidgets('a dragged border sets its column’s width on every row', (tester) async {
      final (editor, _) = await openPage(tester, doc([table()]));
      final cellA = tester.getRect(find.text('A'));
      final cellB = tester.getRect(find.text('B'));
      // Column A's right border, just left of B's padding.
      final border = Offset(cellB.left - 10, cellA.center.dy);

      final drag = await tester.startGesture(border);
      await drag.moveBy(const Offset(-40, 0));
      await drag.moveBy(const Offset(-40, 0));
      await drag.up();
      await tester.pumpAndSettle();

      final rows = ((bodyOf(editor)['content'] as List).first as Map)['content'] as List;
      final widths = [
        for (final row in rows)
          for (final cell in (row as Map)['content'] as List)
            ((cell as Map)['attrs'] as Map?)?['colwidth'],
      ];
      final first = widths[0]! as List;
      expect(widths, [first, null, first, null]);
      expect(tester.getRect(find.text('B')).left, lessThan(cellB.left - 60));
    });
  });

  group('page links', () {
    testWidgets('`[[` searches pages as you type, and Enter links the one picked', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('')]));
      await caret(tester, editor, 0, 0);

      await typeInto(tester, '[', 1);
      await typeInto(tester, '[[', 2);
      await typeInto(tester, '[[Read', 6);
      await tester.pumpAndSettle();

      expect(find.text('Reading list'), findsWidgets);

      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(
        bodyOf(editor),
        doc([
          node('paragraph', [wikilink('Reading list')]),
        ]),
      );
    });

    testWidgets('a page link opens its page', (tester) async {
      await openPage(
        tester,
        doc([
          node('paragraph', [wikilink('Reading list')]),
        ]),
      );

      await tester.tap(find.text('Reading list').last);
      await tester.pumpAndSettle();

      expect(shellWorkspace(tester).tabs.current.value, isA<PageTarget>());
      expect((shellWorkspace(tester).tabs.current.value as PageTarget).path, 'Reading list.md');
    });

    testWidgets('a link this device may not see shows as "No access"', (tester) async {
      await openPage(
        tester,
        doc([
          node('paragraph', [wikilink('?token')]),
        ]),
      );

      expect(find.text('No access'), findsOneWidget);
    });
  });

  group('math and diagrams', () {
    testWidgets('block math draws, and a click edits its TeX in place', (tester) async {
      final (editor, _) = await openPage(
        tester,
        doc([
          {
            'type': 'blockMath',
            'attrs': {'latex': r'x^2'},
          },
        ]),
      );

      expect(find.byType(MathPaint), findsOneWidget);

      // The equation's button; the painted math takes no hits itself.
      await tester.tap(
        find.ancestor(of: find.byType(MathPaint), matching: find.byType(Pressable)).first,
      );
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField).last, r'\frac{a}{b}');
      await tester.pump();

      expect(
        bodyOf(editor),
        doc([
          {
            'type': 'blockMath',
            'attrs': {'latex': r'\frac{a}{b}'},
          },
        ]),
      );

      await tester.enterText(find.byType(TextField).last, r'\frac{a');
      await tester.pump();

      expect(find.text('This formula has a mistake.'), findsOneWidget);
      expect(find.text('Unmatched brace.'), findsNothing);

      await tester.tap(find.text('Details'));
      await tester.pumpAndSettle();

      expect(find.text('Unmatched brace.'), findsOneWidget);

      await tester.tap(find.text('Hide details'));
      await tester.pumpAndSettle();

      expect(find.text('Unmatched brace.'), findsNothing);
    });

    testWidgets('inline math draws in the line', (tester) async {
      await openPage(
        tester,
        doc([
          node('paragraph', [
            text('a '),
            {
              'type': 'inlineMath',
              'attrs': {'latex': 'y'},
            },
          ]),
        ]),
      );

      expect(find.byType(MathPaint), findsOneWidget);
    });

    testWidgets('a Mermaid diagram draws; one that fails shows its source and why', (tester) async {
      Map<String, Object?> mermaid(String source) => {
        'type': 'codeBlock',
        'attrs': {'language': 'mermaid'},
        'content': [text(source)],
      };
      final (editor, backend) = await openPage(tester, doc([mermaid('flowchart TD')]));
      await tester.pumpAndSettle();

      expect(find.byType(SvgPicture), findsOneWidget);
      expect(backend.drawn, ['flowchart TD']);

      editor.replaceAtom(editor.idAt(0), mermaid('oops'));
      await tester.pumpAndSettle();

      expect(find.text('This diagram can’t be drawn.'), findsOneWidget);
      expect(find.textContaining('Unknown diagram type.'), findsNothing);
      expect(find.text('oops'), findsOneWidget);

      await tester.tap(find.text('Details'));
      await tester.pump();

      expect(find.textContaining('Unknown diagram type.'), findsOneWidget);
    });
  });

  testWidgets('a code block’s language is picked from its label', (tester) async {
    final (editor, _) = await openPage(
      tester,
      doc([
        node('codeBlock', [text('x = 1')], {'language': null}),
      ]),
    );

    await tester.tap(find.text('Plain text'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'pyth');
    await tester.pumpAndSettle();
    await tester.tap(find.text('python'));
    await tester.pumpAndSettle();

    expect(editor.lineAt(0).attrs?['language'], 'python');
  });

  testWidgets('a source block offers no language, which would save it as code', (tester) async {
    final page = doc([sourceBlock('> [[Plan]]')]);
    final (editor, _) = await openPage(tester, page);

    expect(find.text('Plain text'), findsNothing);

    editor.setLanguage(editor.lineAt(0).id, 'js');
    expect(bodyOf(editor), page);
  });

  group('properties', () {
    testWidgets('a tag added in the bar saves with the body', (tester) async {
      final (_, backend) = await openPage(tester, doc([p('a')]));

      await tester.tap(find.text('Add a property'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Tags'));
      await tester.pumpAndSettle();
      // A comma adds the tag before it; Done adds the rest.
      await tester.enterText(find.widgetWithText(TextField, 'Empty'), 'work, home');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();

      expect(backend.saved, hasLength(1));
      expect(jsonDecode(backend.saved.single), doc([p('a')]));
      final saved = backend.savedFrontmatter.single;
      expect(jsonDecode(saved.substring(4, saved.length - 5)), {
        'title': 'Journal',
        'tags': ['work', 'home'],
      });
    });

    testWidgets('the title is edited in place as the title property', (tester) async {
      final (_, backend) = await openPage(tester, doc([p('a')]));

      final title = find.ancestor(
        of: find.byWidgetPredicate(
          (widget) => widget is EditableText && widget.controller.text == 'Journal',
        ),
        matching: find.byType(TextField),
      );
      await tester.enterText(title, 'Diary');
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();

      final saved = backend.savedFrontmatter.single;
      expect((jsonDecode(saved.substring(4, saved.length - 5)) as Map)['title'], 'Diary');
    });
  });

  group('render scope', () {
    testWidgets('opening the slash menu rebuilds no line but the one typed in', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('alpha'), p(''), p('gamma')]));
      await caret(tester, editor, 1, 0);

      final counts = BuildCounts()..start();
      await typeInto(tester, '/', 1);
      await tester.pumpAndSettle();
      counts.stop();

      expect(find.byType(SlashMenuCard), findsOneWidget);
      expect(counts.of(EditableText), 1);
      expect(counts.of(LineBody), 0);
      expect(counts.of(LineRow), 0);
      expect(counts.of(PageBody), 0);
    });

    testWidgets('showing the toolbar rebuilds no line', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('alpha'), p('beta')]));
      final id = editor.idAt(0);
      await caret(tester, editor, 0, 0);

      final counts = BuildCounts()..start();
      editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 5)));
      await tester.pumpAndSettle();
      counts.stop();

      expect(find.byType(ToolbarCard), findsOneWidget);
      expect(counts.of(EditableText), 1);
      expect(counts.of(LineBody), 0);
      expect(counts.of(LineRow), 0);
      expect(counts.of(PageBody), 0);
    });

    testWidgets('hovering a row rebuilds only the handles it moves between', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('alpha'), p('beta'), p('gamma')]));

      final counts = BuildCounts()..start();
      editor.hoveredLine.value = editor.idAt(1);
      await tester.pump();
      counts.stop();

      expect(counts.of(LineBody), 0);
      expect(counts.of(EditableText), 0);
    });
  });
}
