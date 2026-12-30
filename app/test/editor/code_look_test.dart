// Code against agent (docs/design.md, Type): code is always boxed, an agent's words never.
import 'package:cortexmd/src/editor/model/inline.dart';
import 'package:cortexmd/src/editor/widgets/atom_block.dart';
import 'package:cortexmd/src/editor/widgets/inline_edges.dart';
import 'package:cortexmd/src/editor/widgets/inline_look.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/threads_panel.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';

Map<String, Object?> _text(String text, [List<Map<String, Object?>> marks = const []]) => {
  'type': 'text',
  'text': text,
  if (marks.isNotEmpty) 'marks': marks,
};

const _code = {'type': 'code'};
const _strike = {'type': 'strike'};
const _range = {
  'type': 'reviewHighlight',
  'attrs': {'commentId': 'c1'},
};

Map<String, Object?> _page(List<Map<String, Object?>> content) => {
  'type': 'doc',
  'content': [
    {'type': 'paragraph', 'content': content},
  ],
};

FakeBackend _agentThread({ProposedChange? change, String note = 'Shorter.'}) => FakeBackend()
  ..reviews[editorPage] = 'review'
  ..threads['review'] = [
    ReviewThread(
      id: 'c1',
      title: '“words”',
      change: change,
      comments: [ThreadComment(id: 'm1', writer: 'Agent', text: note)],
      onPage: true,
    ),
  ];

RenderInlineEdges _edges(WidgetTester tester, Finder within) =>
    tester.renderObject(find.descendant(of: within, matching: find.byType(InlineEdges)).first);

void main() {
  testWidgets('inline code is one chip a line, and takes no room', (tester) async {
    await openPage(
      tester,
      _page([
        _text('Run '),
        _text('restic ', [_code]),
        _text('check', [
          _code,
          {'type': 'bold'},
        ]),
        _text(' tonight.'),
      ]),
    );
    final edges = _edges(tester, find.byType(LineRow));

    expect(edges.chipRects(), hasLength(1));
    expect(
      edges.size,
      tester.getSize(
        find.descendant(of: find.byType(LineRow), matching: find.byType(EditableText)),
      ),
    );
  });

  testWidgets('long inline code wraps, a chip on each line', (tester) async {
    await openPage(
      tester,
      _page([
        _text('restic restore latest ' * 12, const [_code]),
      ]),
    );

    final rects = _edges(tester, find.byType(LineRow)).chipRects();
    expect(rects.length, greaterThan(1));
    expect({for (final rect in rects) rect.top}, hasLength(rects.length));
  });

  testWidgets('a code block’s edge is Rule and adds no height', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Column(
            children: [CodeBox(text: 'ls', label: '', palette: Palette.light)],
          ),
        ),
      ),
    );
    final box = tester.widget<Container>(
      find.descendant(of: find.byType(CodeBox), matching: find.byType(Container)),
    );

    final edge = (box.foregroundDecoration! as BoxDecoration).border! as Border;
    expect(edge.top.color, Palette.light.border);
    expect(edge.top.width, 1);
    expect(
      tester.getSize(find.byType(CodeBox)).height,
      tester.getSize(find.text('ls')).height + 28,
    );
  });

  testWidgets('in an agent’s range, code keeps its box and a strike stays solid', (tester) async {
    await openPage(
      tester,
      _page([
        _text('old ', [_strike, _range]),
        _text('restic', [_code, _range]),
      ]),
      backend: _agentThread(),
    );
    final row = tester.element(find.byType(LineRow).first);
    final palette = Palette.of(row);
    TextStyle style(List<Mark> marks) => const NoteInlineLook().markStyle(row, marks);
    const range = Mark('reviewHighlight', {'commentId': 'c1'});

    final code = style([Mark.code, range]);
    expect(code.color, palette.agent);
    // Its box is the chip, not a fill over the selection; the wash gives way to it.
    expect(code.backgroundColor, isNull);
    expect(code.decorationStyle, TextDecorationStyle.dotted);

    final struck = style([Mark.strike, range]);
    expect(struck.decoration, TextDecoration.combine([TextDecoration.lineThrough]));
    expect(struck.decorationStyle, isNull);

    final linked = style([const Mark('link'), range]);
    expect(linked.decorationStyle, isNull);
    expect(linked.decorationColor, palette.linkLine);

    // The agent's dots are drawn under the struck words, and the code has its chip.
    final edges = _edges(tester, find.byType(LineRow));
    expect(edges.dottedRects(), hasLength(1));
    expect(edges.chipRects(), hasLength(1));
  });

  testWidgets('backticked code in an agent’s note and suggestion is boxed', (tester) async {
    final (editor, _) = await openPage(
      tester,
      _page([
        _text('words', [_range]),
      ]),
      backend: _agentThread(
        change: const ProposedChange(old: 'words', new_: 'run `ls`'),
        note: 'Use `restic check` first.',
      ),
    );
    editor.review!.show();
    await tester.pumpAndSettle();
    final palette = Palette.of(tester.element(find.byType(ThreadCard)));

    final note = find.byType(ThreadComments);
    final shown = tester.widget<SelectableText>(
      find.descendant(of: note, matching: find.byType(SelectableText)),
    );
    expect(shown.textSpan!.toPlainText(), 'Use restic check first.');
    final code = shown.textSpan!.children![1] as TextSpan;
    expect(code.text, 'restic check');
    expect(shown.style!.color, palette.agent);
    expect(_edges(tester, note).chipRects(), hasLength(1));

    final words = find.ancestor(
      of: find.text('words run ls', findRichText: true),
      matching: find.byType(InlineEdges),
    );
    expect(tester.renderObject<RenderInlineEdges>(words).chipRects(), hasLength(1));
  });
}
