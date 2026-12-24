// The editor's model: lines read from and written to md-codec's document, the edits on
// them, undo and redo, and selection mapping.
import 'package:cortexmd/src/editor/model/blocks.dart';
import 'package:cortexmd/src/editor/model/document.dart';
import 'package:cortexmd/src/editor/model/edits.dart';
import 'package:cortexmd/src/editor/model/history.dart';
import 'package:cortexmd/src/editor/model/inline.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/tiptap.dart';

// Runs `change` as one recorded transaction from `before`.
Edit change(
  EditorDocument document,
  History history,
  DocPosition Function(Edit) body, {
  required DocSelection before,
  EditKind kind = EditKind.other,
  DateTime? at,
}) {
  final edit = Edit(document);
  final after = body(edit);
  history.record(
    Transaction(edit.steps, before, DocSelection.collapsed(after), kind, at ?? DateTime(2026)),
  );
  return edit;
}

void main() {
  group('reading and writing', () {
    test('an unchanged document writes back the nodes it was read from', () {
      final source = doc([
        node('heading', [text('Title')], {'level': 2}),
        bullets([
          [p('one')],
          [
            p('two'),
            bullets([
              [p('nested')],
            ]),
          ],
        ]),
        node('blockquote', [p('quoted')]),
        node('horizontalRule', []),
      ]);

      final document = EditorDocument.fromJson(source);

      expect(document.lines.map((line) => line.text), [
        'Title',
        'one',
        'two',
        'nested',
        'quoted',
        '',
      ]);
      expect(document.toJson(), source);
    });

    test('an empty body reads as one empty paragraph', () {
      final document = EditorDocument.fromJson(doc([]));

      expect(document.length, 1);
      expect(document.toJson(), doc([p('')]));
    });
  });

  group('splits', () {
    test('a paragraph splits in place', () {
      final document = EditorDocument.fromJson(doc([p('abcd')]));

      final caret = splitLine(Edit(document), 0, 2);

      expect(document.toJson(), doc([p('ab'), p('cd')]));
      expect(caret, DocPosition(document[1].id, 0));
    });

    test("a list item's first line splits the item", () {
      final document = EditorDocument.fromJson(
        doc([
          bullets([
            [p('ab')],
          ]),
        ]),
      );

      splitLine(Edit(document), 0, 1);

      expect(
        document.toJson(),
        doc([
          bullets([
            [p('a')],
            [p('b')],
          ]),
        ]),
      );
    });

    test('a heading split before its end stays a heading on both sides', () {
      final document = EditorDocument.fromJson(
        doc([
          node('heading', [text('abcd')], {'level': 2}),
        ]),
      );

      splitLine(Edit(document), 0, 2);

      expect(
        document.toJson(),
        doc([
          node('heading', [text('ab')], {'level': 2}),
          node('heading', [text('cd')], {'level': 2}),
        ]),
      );
    });

    test('a heading split at its end goes on as a paragraph', () {
      final document = EditorDocument.fromJson(
        doc([
          node('heading', [text('ab')], {'level': 1}),
        ]),
      );

      splitLine(Edit(document), 0, 2);

      expect(document[1].text, '');
      expect(
        document.toJson(),
        doc([
          node('heading', [text('ab')], {'level': 1}),
          p(''),
        ]),
      );
    });
  });

  group('merges', () {
    test('Backspace at the start of a paragraph joins it to the text line before', () {
      final document = EditorDocument.fromJson(doc([p('ab'), p('cd')]));

      final caret = joinBackward(Edit(document), 1);

      expect(document.toJson(), doc([p('abcd')]));
      expect(caret, DocPosition(document[0].id, 2));
    });

    test('Backspace at the start of the first line does nothing', () {
      final document = EditorDocument.fromJson(doc([p('ab')]));

      expect(joinBackward(Edit(document), 0), isNull);
      expect(document.toJson(), doc([p('ab')]));
    });

    test('Backspace at the start of a top-level list item takes it out of the list', () {
      final document = EditorDocument.fromJson(
        doc([
          bullets([
            [p('a')],
          ]),
        ]),
      );

      joinBackward(Edit(document), 0);

      expect(document.toJson(), doc([p('a')]));
    });

    test('Backspace at the start of a heading turns it into a paragraph', () {
      final document = EditorDocument.fromJson(
        doc([
          node('heading', [text('ab')], {'level': 1}),
        ]),
      );

      joinBackward(Edit(document), 0);

      expect(document.toJson(), doc([p('ab')]));
    });

    test('deleting across lines leaves the first line with the rest of the last', () {
      final document = EditorDocument.fromJson(doc([p('hello'), p('mid'), p('world')]));
      final range = OrderedRange.of(
        document,
        DocSelection(DocPosition(document[0].id, 2), DocPosition(document[2].id, 3)),
      )!;

      final caret = deleteRange(Edit(document), range);

      expect(document.toJson(), doc([p('held')]));
      expect(caret, DocPosition(document[0].id, 2));
    });

    group('text that becomes code keeps its links and equations as Markdown', () {
      Map<String, Object?> code(String value, [bool source = false]) =>
          source ? sourceBlock(value) : node('codeBlock', [text(value)], {'language': null});
      Map<String, Object?> linked(String value, String href, [String? title, String? mark]) => {
        'type': 'text',
        'text': value,
        'marks': [
          {
            'type': 'link',
            'attrs': {'href': href, 'title': title},
          },
          if (mark != null) {'type': mark},
        ],
      };
      final paragraph = node('paragraph', [
        text('End '),
        {
          'type': 'wikilink',
          'attrs': {'target': 'Plan', 'alias': 'the plan'},
        },
        {
          'type': 'wikilink',
          'attrs': {'target': 'New', 'alias': null},
        },
        text(' '),
        {
          'type': 'inlineMath',
          'attrs': {'latex': 'x^2'},
        },
        {'type': 'hardBreak'},
        linked('a ', r'https://a.b/\(c d)', 'say "t"'),
        linked('b', r'https://a.b/\(c d)', 'say "t"', 'bold'),
        text(' '),
        linked('https://c.d/', 'https://c.d/'),
      ]);
      const written =
          r'End [[Plan|the plan]][[New]] $x^2$'
          '\n'
          r'[a b](<https://a.b/\\(c d)> "say \"t\"") https://c.d/';

      for (final source in [false, true]) {
        final page = doc([code('x', source), paragraph]);
        final joined = doc([code('x$written', source)]);

        test('on Backspace, source block $source', () {
          final document = EditorDocument.fromJson(page);

          final caret = joinBackward(Edit(document), 1);

          expect(document.toJson(), joined);
          expect(caret, DocPosition(document[0].id, 1));
        });

        test('on Delete, source block $source', () {
          final document = EditorDocument.fromJson(page);

          joinForward(Edit(document), 0);

          expect(document.toJson(), joined);
        });
      }

      test('on a deletion from code into the text', () {
        final document = EditorDocument.fromJson(doc([code('xyz'), paragraph]));
        final range = OrderedRange.of(
          document,
          DocSelection(DocPosition(document[0].id, 1), DocPosition(document[1].id, 4)),
        )!;

        deleteRange(Edit(document), range);

        expect(document.toJson(), doc([code('x${written.substring(4)}')]));
      });

      test('on Turn into code, the caret staying in its place', () {
        final document = EditorDocument.fromJson(doc([paragraph]));

        final caret = turnInto(Edit(document), 0, BlockType.code, 5);

        expect(document.toJson(), doc([code(written)]));
        expect(caret, DocPosition(document[0].id, 'End [[Plan|the plan]]'.length));
      });
    });

    group('a source block', () {
      final page = doc([p('ab'), sourceBlock('> [[Plan]]')]);

      test('stays one on Backspace at its start', () {
        final document = EditorDocument.fromJson(page);

        expect(joinBackward(Edit(document), 1), isNull);
        expect(document.toJson(), page);
      });

      test('does not join the line before it on Delete', () {
        final document = EditorDocument.fromJson(page);

        expect(joinForward(Edit(document), 0), isNull);
        expect(document.toJson(), page);
      });

      test('keeps what a deletion from the line before leaves of it', () {
        final document = EditorDocument.fromJson(page);
        final range = OrderedRange.of(
          document,
          DocSelection(DocPosition(document[0].id, 1), DocPosition(document[1].id, 2)),
        )!;

        final caret = deleteRange(Edit(document), range);

        expect(document.toJson(), doc([p('a'), sourceBlock('[[Plan]]')]));
        expect(caret, DocPosition(document[0].id, 1));
      });

      test('is one on both sides of a split', () {
        final document = EditorDocument.fromJson(doc([sourceBlock('> a\n> b')]));

        splitLine(Edit(document), 0, 3);

        expect(document.toJson(), doc([sourceBlock('> a'), sourceBlock('\n> b')]));
      });
    });

    test('Delete at the end of a line joins the next one', () {
      final document = EditorDocument.fromJson(doc([p('ab'), p('cd')]));

      joinForward(Edit(document), 0);

      expect(document.toJson(), doc([p('abcd')]));
    });
  });

  group('nesting', () {
    final flat = doc([
      bullets([
        [p('a')],
        [p('b')],
      ]),
    ]);
    final nested = doc([
      bullets([
        [
          p('a'),
          bullets([
            [p('b')],
          ]),
        ],
      ]),
    ]);

    test('Tab moves an item into the one before it', () {
      final document = EditorDocument.fromJson(flat);

      expect(indentItem(Edit(document), 1), isTrue);
      expect(document.toJson(), nested);
    });

    test('Tab on the first item of a list does nothing', () {
      final document = EditorDocument.fromJson(flat);

      expect(indentItem(Edit(document), 0), isFalse);
      expect(document.toJson(), flat);
    });

    test('Shift+Tab moves a nested item back out', () {
      final document = EditorDocument.fromJson(nested);

      expect(outdentItem(Edit(document), 1), isTrue);
      expect(document.toJson(), flat);
    });

    test('Shift+Tab on a top-level item does nothing', () {
      final document = EditorDocument.fromJson(flat);

      expect(outdentItem(Edit(document), 0), isFalse);
    });
  });

  group('marks', () {
    test('bold over a selection across two lines marks both parts', () {
      final document = EditorDocument.fromJson(doc([p('abc'), p('def')]));
      final range = OrderedRange.of(
        document,
        DocSelection(DocPosition(document[0].id, 1), DocPosition(document[1].id, 2)),
      )!;

      markRange(Edit(document), range, Mark.bold);

      expect(
        document.toJson(),
        doc([
          node('paragraph', [
            text('a'),
            text('bc', ['bold']),
          ]),
          node('paragraph', [
            text('de', ['bold']),
            text('f'),
          ]),
        ]),
      );
    });

    test('bold over text that is all bold takes it off', () {
      final document = EditorDocument.fromJson(
        doc([
          node('paragraph', [
            text('ab', ['bold']),
          ]),
        ]),
      );
      final range = OrderedRange.of(
        document,
        DocSelection(DocPosition(document[0].id, 0), DocPosition(document[0].id, 2)),
      )!;

      markRange(Edit(document), range, Mark.bold);

      expect(document.toJson(), doc([p('ab')]));
    });

    test('text typed after a link does not take the link', () {
      final inline = Inline.fromJson([
        {
          'type': 'text',
          'text': 'ab',
          'marks': [
            {'type': 'bold'},
            {
              'type': 'link',
              'attrs': {'href': 'https://example.org'},
            },
          ],
        },
      ]);

      expect(inline.marksAt(2), [Mark.bold]);
    });

    test('text typed after a link no app opens is plain', () {
      final inline = Inline.fromJson([
        {
          'type': 'text',
          'text': '[a](obsidian://b)',
          'marks': [
            {'type': 'plainLink'},
          ],
        },
      ]);

      expect(inline.marksAt(17), isEmpty);
    });
  });

  group('Markdown shortcuts', () {
    Map<String, Object?> typed(String value) {
      final document = EditorDocument.fromJson(doc([p(value)]));
      markdownShortcut(Edit(document), 0, value.indexOf(' ') + 1);
      return document.toJson();
    }

    test('`## ` makes a level 2 heading', () {
      expect(
        typed('## hi'),
        doc([
          node('heading', [text('hi')], {'level': 2}),
        ]),
      );
    });

    test('`#### ` is left as text', () {
      expect(typed('#### hi'), doc([p('#### hi')]));
    });

    test('`- ` makes a bullet item', () {
      expect(
        typed('- hi'),
        doc([
          bullets([
            [p('hi')],
          ]),
        ]),
      );
    });

    test('`3. ` makes an ordered list starting at 3', () {
      expect(
        typed('3. hi'),
        doc([
          node(
            'orderedList',
            [
              node('listItem', [p('hi')]),
            ],
            {'start': 3},
          ),
        ]),
      );
    });

    test('`[x] ` makes a ticked task', () {
      expect(
        typed('[x] hi'),
        doc([
          node('taskList', [
            node('taskItem', [p('hi')], {'checked': true}),
          ]),
        ]),
      );
    });

    test('`> ` makes a quote', () {
      expect(
        typed('> hi'),
        doc([
          node('blockquote', [p('hi')]),
        ]),
      );
    });

    test('```` ```js ```` makes a code block', () {
      expect(
        typed('```js hi'),
        doc([
          node('codeBlock', [text('hi')], {'language': 'js'}),
        ]),
      );
    });

    test('`- ` under a bullet list joins that list', () {
      final document = EditorDocument.fromJson(
        doc([
          bullets([
            [p('a')],
          ]),
          p('- b'),
        ]),
      );

      markdownShortcut(Edit(document), 1, 2);

      expect(
        document.toJson(),
        doc([
          bullets([
            [p('a')],
            [p('b')],
          ]),
        ]),
      );
    });
  });

  group('undo and redo', () {
    test('undo takes back a split and redo puts it back', () {
      final source = doc([p('abcd')]);
      final document = EditorDocument.fromJson(source);
      final history = History();
      final start = DocSelection.collapsed(DocPosition(document[0].id, 2));

      change(document, history, (edit) => splitLine(edit, 0, 2), before: start);
      final undone = history.undo(document)!;

      expect(document.toJson(), source);
      expect(undone.before, start);

      history.redo(document);

      expect(document.toJson(), doc([p('ab'), p('cd')]));
    });

    test('a nesting undoes in one step with all its lines', () {
      final source = doc([
        bullets([
          [p('a')],
          [p('b')],
        ]),
      ]);
      final document = EditorDocument.fromJson(source);
      final history = History();
      final id = document[1].id;

      change(document, history, (edit) {
        indentItem(edit, 1);
        return DocPosition(id, 0);
      }, before: DocSelection.collapsed(DocPosition(id, 0)));
      history.undo(document);

      expect(document.toJson(), source);
    });

    group('typing', () {
      DocPosition type(Edit edit, int at, String value) =>
          replaceText(edit, 0, at, at, value, const []);

      EditorDocument typeTwice(Duration gap) {
        final document = EditorDocument.fromJson(doc([p('hello')]));
        final history = History();
        final id = document[0].id;
        final t0 = DateTime(2026);
        change(
          document,
          history,
          (edit) => type(edit, 5, '!'),
          before: DocSelection.collapsed(DocPosition(id, 5)),
          kind: EditKind.typing,
          at: t0,
        );
        change(
          document,
          history,
          (edit) => type(edit, 6, '?'),
          before: DocSelection.collapsed(DocPosition(id, 6)),
          kind: EditKind.typing,
          at: t0.add(gap),
        );
        history.undo(document);
        return document;
      }

      test('a run typed within a second undoes as one step', () {
        expect(typeTwice(const Duration(milliseconds: 999)).toJson(), doc([p('hello')]));
      });

      test('a pause of a second starts a new step', () {
        expect(typeTwice(const Duration(milliseconds: 1000)).toJson(), doc([p('hello!')]));
      });
    });

    test('a new change clears redo', () {
      final document = EditorDocument.fromJson(doc([p('ab')]));
      final history = History();
      final start = DocSelection.collapsed(DocPosition(document[0].id, 1));

      change(document, history, (edit) => splitLine(edit, 0, 1), before: start);
      history.undo(document);
      change(document, history, (edit) => splitLine(edit, 0, 2), before: start);

      expect(history.canRedo, isFalse);
    });
  });

  group('selection mapping', () {
    final document = EditorDocument.fromJson(doc([p('abc'), p('defg'), p('hi')]));

    test('a backward selection orders its ends and slices each line', () {
      final range = OrderedRange.of(
        document,
        DocSelection(DocPosition(document[2].id, 1), DocPosition(document[0].id, 2)),
      )!;

      expect((range.startLine, range.startOffset, range.endLine, range.endOffset), (0, 2, 2, 1));
      expect(range.sliceOf(0, 3), const TextSelection(baseOffset: 3, extentOffset: 2));
      expect(range.sliceOf(1, 4), const TextSelection(baseOffset: 4, extentOffset: 0));
      expect(range.sliceOf(2, 2), const TextSelection(baseOffset: 1, extentOffset: 0));
    });

    test('a selection naming a removed line maps to nothing', () {
      expect(OrderedRange.of(document, DocSelection.collapsed(const DocPosition(999, 0))), isNull);
    });
  });
}
