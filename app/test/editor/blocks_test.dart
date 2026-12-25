// Whole-block changes on the line model: toggles read, written and edited, turning a line
// into another block, putting blocks in, moving, copying and deleting them, and tables'
// rows and columns.
import 'package:cortexmd/src/editor/model/blocks.dart';
import 'package:cortexmd/src/editor/model/document.dart';
import 'package:cortexmd/src/editor/model/edits.dart';
import 'package:cortexmd/src/editor/model/table_ops.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/tiptap.dart';

Map<String, Object?> toggle(String summary, List<Object?> body) => {
  'type': 'details',
  'content': [
    {
      'type': 'detailsSummary',
      'content': ?(summary.isEmpty ? null : [text(summary)]),
    },
    {'type': 'detailsContent', 'content': body},
  ],
};

// Runs `body` as an edit of the document read from `source`; the document written after.
Map<String, Object?> edited(Map<String, Object?> source, void Function(Edit edit) body) {
  final document = EditorDocument.fromJson(source);
  body(Edit(document));
  return document.toJson();
}

void main() {
  group('toggles', () {
    final source = doc([
      toggle('Summary', [p('inside'), p('more')]),
      p('after'),
    ]);

    test('a toggle reads as its summary line then its body lines, and writes back', () {
      final document = EditorDocument.fromJson(source);

      expect(document.lines.map((line) => line.text), ['Summary', 'inside', 'more', 'after']);
      expect(document[0].isSummary, isTrue);
      expect(document.toJson(), source);
    });

    test('Enter in the summary puts the rest at the top of the body', () {
      expect(
        edited(source, (edit) => splitLine(edit, 0, 3)),
        doc([
          toggle('Sum', [p('mary'), p('inside'), p('more')]),
          p('after'),
        ]),
      );
    });

    test('Backspace at the start of the summary unwraps the toggle', () {
      expect(
        edited(source, (edit) => joinBackward(edit, 0)),
        doc([p('Summary'), p('inside'), p('more'), p('after')]),
      );
    });
  });

  group('turn into', () {
    test('a paragraph turns into a heading', () {
      expect(
        edited(doc([p('a')]), (edit) => turnInto(edit, 0, BlockType.heading2, 0)),
        doc([
          node('heading', [text('a')], {'level': 2}),
        ]),
      );
    });

    test('a list item turns into a paragraph out of its list', () {
      expect(
        edited(
          doc([
            bullets([
              [p('a')],
            ]),
          ]),
          (edit) => turnInto(edit, 0, BlockType.text, 0),
        ),
        doc([p('a')]),
      );
    });

    test('a paragraph turns into a toggle with an empty body', () {
      final written = edited(doc([p('a')]), (edit) => turnInto(edit, 0, BlockType.toggle, 0));

      expect(((written['content'] as List).single as Map)['type'], 'details');
      expect(EditorDocument.fromJson(written).lines.map((line) => line.text), ['a', '']);
    });

    test('a quote turns into a callout rather than one inside the other', () {
      final written = edited(
        doc([
          node('blockquote', [p('q')]),
        ]),
        (edit) => turnInto(edit, 0, BlockType.callout, 0),
      );

      expect(
        written,
        doc([
          node('callout', [p('q')], {'kind': 'INFO', 'title': ''}),
        ]),
      );
    });

    for (final (type, wrapper) in [
      (BlockType.quote, (Object? block) => node('blockquote', [block])),
      (
        BlockType.callout,
        (Object? block) => node('callout', [block], {'kind': 'INFO', 'title': ''}),
      ),
    ]) {
      test('a source block goes in a ${type.name} as it is', () {
        final source = sourceBlock('> [[Plan]]');

        expect(edited(doc([source]), (edit) => turnInto(edit, 0, type, 0)), doc([wrapper(source)]));
      });
    }

    for (final type in BlockType.values.where(
      (type) => type != BlockType.quote && type != BlockType.callout,
    )) {
      test('a source block does not turn into ${type.name}, which would lose its links', () {
        final document = EditorDocument.fromJson(doc([sourceBlock('> [[Plan]]')]));
        final edit = Edit(document);

        expect(turnInto(edit, 0, type, 0), isNull);
        expect(edit.steps, isEmpty);
      });
    }

    test('a block already of that type is left as it is', () {
      final document = EditorDocument.fromJson(doc([p('a')]));
      final edit = Edit(document);

      expect(turnInto(edit, 0, BlockType.text, 0), isNull);
      expect(edit.steps, isEmpty);
    });
  });

  group('blocks', () {
    final rule = {'type': 'horizontalRule'};

    test('a block put in on an empty line takes its place, the line following it', () {
      expect(edited(doc([p('')]), (edit) => insertAtom(edit, 0, rule)), doc([rule, p('')]));
    });

    test('a block put in after text goes below it with an empty line after', () {
      expect(
        edited(doc([p('a')]), (edit) => insertAtom(edit, 0, rule)),
        doc([p('a'), rule, p('')]),
      );
    });

    test('a block moves after another', () {
      expect(
        edited(doc([p('a'), p('b'), p('c')]), (edit) => moveBlock(edit, 0, 2, after: true)),
        doc([p('b'), p('c'), p('a')]),
      );
    });

    test('a toggle moves with its body', () {
      expect(
        edited(
          doc([
            p('top'),
            toggle('T', [p('in')]),
          ]),
          (edit) => moveBlockBy(edit, 1, -1),
        ),
        doc([
          toggle('T', [p('in')]),
          p('top'),
        ]),
      );
    });

    test('a list item moved after an item of another list of its kind joins that list', () {
      expect(
        edited(
          doc([
            bullets([
              [p('a')],
            ]),
            p('x'),
            bullets([
              [p('b')],
            ]),
          ]),
          (edit) => moveBlock(edit, 0, 2, after: true),
        ),
        doc([
          p('x'),
          bullets([
            [p('b')],
            [p('a')],
          ]),
        ]),
      );
    });

    test('a block moved onto itself does nothing', () {
      final document = EditorDocument.fromJson(doc([p('a'), p('b')]));

      expect(moveBlock(Edit(document), 0, 0, after: true), isNull);
      expect(moveBlock(Edit(document), 0, 1, after: false), isNull);
    });

    test('a list item duplicates within its list', () {
      expect(
        edited(
          doc([
            bullets([
              [p('a')],
            ]),
          ]),
          (edit) => duplicateBlock(edit, 0),
        ),
        doc([
          bullets([
            [p('a')],
            [p('a')],
          ]),
        ]),
      );
    });

    test('deleting the only block leaves an empty line', () {
      expect(edited(doc([p('a')]), (edit) => deleteBlock(edit, 0)), doc([p('')]));
    });

    test('deleting a toggle takes its body too', () {
      expect(
        edited(
          doc([
            toggle('T', [p('in')]),
            p('after'),
          ]),
          (edit) => deleteBlock(edit, 0),
        ),
        doc([p('after')]),
      );
    });
  });

  group('tables', () {
    final table = newTable(2, 2);

    test('a new table has a header row', () {
      expect(rowCount(table), 2);
      expect(columnCount(table), 2);
      expect(isHeader(table, 0, 1), isTrue);
      expect(isHeader(table, 1, 1), isFalse);
    });

    test('a cell is set without touching the others', () {
      final set = setCell(table, 1, 0, [text('x')]);

      expect(cellContent(set, 1, 0), [text('x')]);
      expect(cellContent(set, 1, 1), isNull);
      expect(cellContent(table, 1, 0), isNull);
    });

    test('rows and columns are added and taken out', () {
      final wider = addColumn(addRow(table, 1), 0);

      expect(rowCount(wider), 3);
      expect(columnCount(wider), 3);
      expect(isHeader(wider, 0, 0), isTrue);
      expect(isHeader(wider, 1, 0), isFalse);
      expect(rowCount(removeRow(wider, 1)), 2);
      expect(columnCount(removeColumn(wider, 0)), 2);
    });

    test('the last row or column stays', () {
      final one = newTable(1, 1);

      expect(removeRow(one, 0), one);
      expect(removeColumn(one, 0), one);
    });
  });
}
