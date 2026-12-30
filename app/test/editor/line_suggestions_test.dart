// An agent's suggestions drawn on their line: which ones are, how they look and read, and that
// the text, caret and scrolling don't know them.
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/inline_edges.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/line_suggestions.dart';
import 'package:cortexmd/src/editor/widgets/threads_panel.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/hands.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';

Map<String, Object?> _text(String text, {String? thread, bool code = false}) => {
  'type': 'text',
  'text': text,
  if (thread != null || code)
    'marks': [
      if (code) {'type': 'code'},
      if (thread != null)
        {
          'type': 'reviewHighlight',
          'attrs': {'commentId': thread},
        },
    ],
};

Map<String, Object?> _paragraph(List<Map<String, Object?>> content) => {
  'type': 'paragraph',
  'content': content,
};

Map<String, Object?> _page(List<Map<String, Object?>> lines) => {'type': 'doc', 'content': lines};

// Three paragraphs; the second holds thread c1's passage.
final _body = _page([
  _paragraph([_text('First line.')]),
  _paragraph([_text('Keep '), _text('this passage', thread: 'c1'), _text(' short.')]),
  _paragraph([_text('Last line.')]),
]);

ReviewThread _suggest(String old, String words, {String id = 'c1'}) => ReviewThread(
  id: id,
  title: '“$old”',
  change: ProposedChange(old: old, new_: words),
  comments: const [ThreadComment(id: 'm1', writer: 'Agent', text: 'Why so.')],
  onPage: true,
);

final _shorter = _suggest('this passage', 'this part');

FakeBackend _backend(List<ReviewThread> threads, {PageRights? rights}) {
  final backend = FakeBackend();
  backend.reviews[editorPage] = 'review';
  backend.threads['review'] = threads;
  if (rights != null) backend.rights[editorPage] = rights;
  return backend;
}

Future<EditorController> _open(
  WidgetTester tester,
  List<ReviewThread> threads, {
  Map<String, Object?>? body,
}) async => (await openPage(tester, body ?? _body, backend: _backend(threads))).$1;

// The rail in the page; the panel's card has its own.
Finder get _rail => find.descendant(
  of: find.byType(SuggestionRail),
  matching: find.byWidgetPredicate(
    (each) => each is CustomPaint && each.painter is AgentRailPainter,
  ),
);

// Everything a drawn suggestion's words say, top to bottom.
List<String> _words(WidgetTester tester) => [
  for (final each in tester.widgetList<Text>(
    find.descendant(of: find.byType(SuggestedWords), matching: find.byType(Text)),
  ))
    each.textSpan!.toPlainText(),
];

// The style each run of line `index` is drawn in, by its text.
Map<String, TextStyle?> _styles(EditorController editor, int index) {
  final styles = <String, TextStyle?>{};
  editor.handleOf(editor.idAt(index))!.render!.text!.visitChildren((span) {
    if (span is TextSpan && span.text != null) styles[span.text!] = span.style;
    return true;
  });
  return styles;
}

bool _struck(EditorController editor, int index, String text) =>
    _styles(editor, index)[text]?.decoration == TextDecoration.lineThrough;

Offset _over(EditorController editor, int index, int offset) {
  final render = editor.handleOf(editor.idAt(index))!.render!;
  final caret = render.getLocalRectForCaret(TextPosition(offset: offset));
  return render.localToGlobal(caret.center + const Offset(2, 0));
}

double _top(WidgetTester tester, EditorController editor, int index) {
  final render = editor.handleOf(editor.idAt(index))!.render!;
  return render.localToGlobal(Offset.zero).dy;
}

double _bottom(WidgetTester tester, EditorController editor, int index) {
  final render = editor.handleOf(editor.idAt(index))!.render!;
  return render.localToGlobal(Offset(0, render.size.height)).dy;
}

void main() {
  group('drawn', () {
    testWidgets('old words struck, new words after them, a rail beside the block', (tester) async {
      final editor = await _open(tester, [_shorter]);
      final palette = Palette.of(tester.element(find.byType(LineRow).first));

      final old = _styles(editor, 1)['this passage']!;
      expect(old.decoration, TextDecoration.lineThrough);
      expect(old.color, palette.muted);
      expect(old.backgroundColor, Palette.clear);
      expect(_struck(editor, 1, 'Keep '), isFalse);

      expect(_words(tester), ['this part']);
      final words = tester.widget<Text>(find.text('this part')).textSpan! as TextSpan;
      expect(words.style!.fontFamily, Font.mono);
      expect(words.style!.color, palette.agent);
      final run = words.children!.single as TextSpan;
      expect(run.style!.decorationStyle, TextDecorationStyle.dotted);
      expect(run.style!.backgroundColor, Palette.clear);
      expect(
        tester.getTopLeft(find.text('this part')).dy,
        greaterThanOrEqualTo(_bottom(tester, editor, 1)),
      );

      final rail = tester.getRect(_rail);
      expect(rail.right, lessThan(_over(editor, 1, 0).dx));
      expect(rail.top, lessThanOrEqualTo(_top(tester, editor, 1)));
      expect(rail.bottom, greaterThanOrEqualTo(tester.getBottomLeft(find.text('this part')).dy));
    });

    testWidgets('code keeps its box in the new words', (tester) async {
      final backend = _backend([_suggest('this passage', 'run `make`')])
        ..docs['run `make`'] = _page([
          _paragraph([_text('run '), _text('make', code: true)]),
        ]);
      await openPage(tester, _body, backend: backend);

      final edges = tester.renderObject<RenderInlineEdges>(
        find.descendant(of: find.byType(SuggestedWords), matching: find.byType(InlineEdges)),
      );
      expect(edges.chipRects(), hasLength(1));
    });

    testWidgets('one that only deletes strikes the words and adds none', (tester) async {
      final editor = await _open(tester, [_suggest('this passage', '')]);

      expect(_struck(editor, 1, 'this passage'), isTrue);
      expect(_rail, findsOneWidget);
      expect(_words(tester), isEmpty);
    });

    testWidgets('one that only inserts repeats the old words in the new', (tester) async {
      final editor = await _open(tester, [_suggest('this passage', 'this passage, always')]);

      expect(_struck(editor, 1, 'this passage'), isTrue);
      expect(_words(tester), ['this passage, always']);
    });

    testWidgets('a page link in the passage is struck too', (tester) async {
      final link = {
        'type': 'wikilink',
        'attrs': {'target': 'Plan', 'alias': null},
        'marks': (_text('', thread: 'c1'))['marks'],
      };
      final body = _page([
        _paragraph([_text('Keep '), _text('see ', thread: 'c1'), link, _text(' short.')]),
      ]);
      await _open(tester, [_suggest('see [[Plan]]', 'nothing')], body: body);

      expect(_words(tester), ['nothing']);
      final edges = tester.renderObject<RenderInlineEdges>(
        find.descendant(of: find.byType(LineRow), matching: find.byType(InlineEdges)).first,
      );
      expect(edges.struckRects(), hasLength(1));
    });

    testDesktop('a heading’s fold caret stands clear of the rail at any text size', (tester) async {
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final body = _page([
        {
          'type': 'heading',
          'attrs': {'level': 2},
          'content': [_text('Keep '), _text('this passage', thread: 'c1')],
        },
        _paragraph([_text('Under it.')]),
      ]);
      await _open(tester, [_shorter], body: body);
      for (final scale in [1.0, 2.0]) {
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        await tester.pumpAndSettle();
        // The arrow fills the middle half of its icon, which is turned.
        final caret = find.byIcon(AppIcons.foldCaret).first;
        final right = tester.getCenter(caret).dx + tester.getSize(caret).width / 4;
        expect(right, lessThan(tester.getRect(_rail).left));
      }
      await tester.tapAt(tester.getCenter(find.byIcon(AppIcons.foldCaret).first));
      await tester.pumpAndSettle();
      expect(find.text('Under it.').hitTestable(), findsNothing);
    });

    testWidgets('several on a line, in the order of their passages', (tester) async {
      final body = _page([
        _paragraph([_text('One', thread: 'c1'), _text(' and '), _text('two', thread: 'c2')]),
      ]);
      final editor = await _open(tester, [
        _suggest('two', '2', id: 'c2'),
        _suggest('One', '1'),
      ], body: body);

      expect(_struck(editor, 0, 'One'), isTrue);
      expect(_struck(editor, 0, 'two'), isTrue);
      expect(_words(tester), ['1', '2']);
      expect(_rail, findsOneWidget);
    });

    testWidgets('on a page that can only be read', (tester) async {
      final backend = _backend([
        _shorter,
      ], rights: const PageRights(access: EditAccess.read, startsThreads: false));
      final (editor, _) = await openPage(tester, _body, backend: backend);

      expect(_struck(editor, 1, 'this passage'), isTrue);
      expect(_words(tester), ['this part']);
      expect(_rail, findsOneWidget);
    });

    testWidgets('screen readers hear it as a suggestion, once', (tester) async {
      final semantics = tester.ensureSemantics();
      await _open(tester, [_shorter]);

      expect(
        find.semantics.byLabel('Your agent suggests “this part” instead of “this passage”.'),
        findsOne,
      );
      expect(find.semantics.byLabel('this part'), findsNothing);
      semantics.dispose();
    });

    testWidgets('screen readers hear one that only deletes', (tester) async {
      final semantics = tester.ensureSemantics();
      await _open(tester, [_suggest('this passage', '')]);

      expect(find.semantics.byLabel('Your agent suggests deleting “this passage”.'), findsOne);
      semantics.dispose();
    });
  });

  group('in the panel only', () {
    Future<void> expectPanelOnly(WidgetTester tester, EditorController editor) async {
      expect(_rail, findsNothing);
      expect(_words(tester), isEmpty);
      for (var index = 0; index < editor.lineCount; index++) {
        for (final style in _styles(editor, index).values) {
          expect(style?.decoration, isNot(TextDecoration.lineThrough));
        }
      }
      editor.review!.show();
      await tester.pumpAndSettle();
      expect(find.byType(ThreadCard), findsWidgets);
    }

    testWidgets('one whose passage reads differently now', (tester) async {
      final editor = await _open(tester, [_suggest('that passage', 'this part')]);
      await expectPanelOnly(tester, editor);
    });

    testWidgets('one whose passage spans lines', (tester) async {
      final body = _page([
        _paragraph([_text('One end', thread: 'c1')]),
        _paragraph([_text('and the other', thread: 'c1')]),
      ]);
      final editor = await _open(tester, [
        _suggest('One end\n\nand the other', 'Both'),
      ], body: body);
      await expectPanelOnly(tester, editor);
    });

    testWidgets('one whose passage stands twice on its line', (tester) async {
      final body = _page([
        _paragraph([_text('One', thread: 'c1'), _text(' and '), _text('One', thread: 'c1')]),
      ]);
      final editor = await _open(tester, [_suggest('One', '1')], body: body);
      await expectPanelOnly(tester, editor);
    });

    testWidgets('a person’s comment, and an agent’s without a change', (tester) async {
      final body = _page([
        _paragraph([_text('Mine', thread: 'c1'), _text(' and '), _text('its', thread: 'c2')]),
      ]);
      final editor = await _open(tester, const [
        ReviewThread(
          id: 'c1',
          title: '“Mine”',
          comments: [ThreadComment(id: 'm1', writer: 'User', text: 'Why?')],
          onPage: true,
        ),
        ReviewThread(
          id: 'c2',
          title: '“its”',
          comments: [ThreadComment(id: 'm2', writer: 'Agent', text: 'Hm.')],
          onPage: true,
        ),
      ], body: body);
      await expectPanelOnly(tester, editor);
    });
  });

  group('never in the text', () {
    testWidgets('typing beside it saves, and undoes to, the page without it', (tester) async {
      final editor = await _open(tester, [_shorter]);
      await caret(tester, editor, 1, 24);

      expect(await typeAsPlatform(tester, 'ly'), 'Keep this passage short.ly');
      expect(_words(tester), ['this part']);
      expect(editor.toJsonString(), isNot(contains('this part')));

      await press(tester, LogicalKeyboardKey.keyZ, control: true);
      expect(bodyOf(editor), _body);
      expect(_words(tester), ['this part']);
    });

    testWidgets('copying the whole page leaves it out', (tester) async {
      final clipboard = FakeClipboard(tester);
      final editor = await _open(tester, [_shorter]);
      editor.setSelection(
        DocSelection(DocPosition(editor.idAt(0), 0), DocPosition(editor.idAt(2), 10)),
      );
      await tester.pumpAndSettle();

      await press(tester, LogicalKeyboardKey.keyC, control: true);
      expect(clipboard.text, contains('this passage'));
      expect(clipboard.text, isNot(contains('this part')));
    });

    testWidgets('the arrow keys step over it', (tester) async {
      final editor = await _open(tester, [_shorter]);
      await caret(tester, editor, 1, 24);

      await press(tester, LogicalKeyboardKey.arrowRight);
      expect(editor.selection!.extent, DocPosition(editor.idAt(2), 0));
      await press(tester, LogicalKeyboardKey.arrowLeft);
      expect(editor.selection!.extent, DocPosition(editor.idAt(1), 24));
      await press(tester, LogicalKeyboardKey.arrowDown);
      expect(editor.selection!.extent.line, editor.idAt(2));
      await press(tester, LogicalKeyboardKey.arrowUp);
      expect(editor.selection!.extent.line, editor.idAt(1));
    });

    testWidgets('a tap on the old words and on the lines around lands where it points', (
      tester,
    ) async {
      final editor = await _open(tester, [_shorter]);
      for (final (index, offset) in [(1, 2), (2, 4), (0, 3)]) {
        await tester.tapAt(_over(editor, index, offset));
        await tester.pump(kDoubleTapTimeout);
        expect(editor.selection!.extent, DocPosition(editor.idAt(index), offset));
      }
    });

    testWidgets('a drag across it selects the lines’ text', (tester) async {
      final editor = await _open(tester, [_shorter]);
      final mouse = await tester.startGesture(_over(editor, 1, 2), kind: PointerDeviceKind.mouse);
      await tester.pump();
      await mouse.moveTo(tester.getCenter(find.text('this part')));
      await tester.pump();
      expect(editor.selection!.extent.line, isIn([editor.idAt(1), editor.idAt(2)]));
      await mouse.moveTo(_over(editor, 2, 4));
      await tester.pump();
      await mouse.up();
      await tester.pumpAndSettle();

      expect(editor.selection!.base, DocPosition(editor.idAt(1), 2));
      expect(editor.selection!.extent, DocPosition(editor.idAt(2), 4));
    });

    testWidgets('it stays while an input method composes beside the passage', (tester) async {
      final editor = await _open(tester, [_shorter]);
      await caret(tester, editor, 1, 0);
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: 'にKeep this passage short.',
          selection: TextSelection.collapsed(offset: 1),
          composing: TextRange(start: 0, end: 1),
        ),
      );
      await tester.pump();

      expect(_struck(editor, 1, 'this passage'), isTrue);
      expect(_words(tester), ['this part']);
    });
  });

  group('follows its line and thread', () {
    testWidgets('editing the passage leaves it to the panel, undo draws it again', (tester) async {
      final editor = await _open(tester, [_shorter]);
      final plain = _top(tester, editor, 2);
      await caret(tester, editor, 1, 10);

      await typeInto(tester, 'Keep this Xpassage short.', 11);
      await tester.pump();
      expect(_struck(editor, 1, 'this Xpassage'), isFalse);
      expect(_words(tester), isEmpty);
      expect(_rail, findsNothing);
      expect(_top(tester, editor, 2), lessThan(plain));

      await press(tester, LogicalKeyboardKey.keyZ, control: true);
      await tester.pump();
      expect(_struck(editor, 1, 'this passage'), isTrue);
      expect(_words(tester), ['this part']);
      expect(_top(tester, editor, 2), plain);
    });

    // With a mouse: a finger's comment button makes the row taller than its line already.
    testDesktop('one arriving, changing and going moves the lines below by its height', (
      tester,
    ) async {
      final editor = await _open(tester, const []);
      final without = _top(tester, editor, 2);

      editor.review!.threads.value = [_shorter];
      await tester.pump();
      expect(_struck(editor, 1, 'this passage'), isTrue);
      final short = tester.getRect(find.text('this part'));
      final gap = _top(tester, editor, 2) - short.bottom;
      expect(gap, greaterThan(0));
      expect(_top(tester, editor, 2), greaterThan(without));

      final long = 'this part, ' * 40;
      editor.review!.threads.value = [_suggest('this passage', long)];
      await tester.pump();
      final wrapped = tester.getRect(find.text(long));
      expect(wrapped.height, greaterThan(short.height * 2));
      expect(_top(tester, editor, 2), moreOrLessEquals(wrapped.bottom + gap));

      editor.review!.threads.value = const [];
      await tester.pump();
      expect(_struck(editor, 1, 'this passage'), isFalse);
      expect(_rail, findsNothing);
      expect(_top(tester, editor, 2), without);
    });

    testWidgets('accepting puts the words in the text and takes the drawing away', (tester) async {
      final backend = _backend([_shorter]);
      final (editor, _) = await openPage(tester, _body, backend: backend);
      backend.reviews.remove(editorPage);
      backend.revs[editorPage] = 'rev-accepted';
      backend.bodies[editorPage] = jsonEncode(
        _page([
          _paragraph([_text('First line.')]),
          _paragraph([_text('Keep this part short.')]),
          _paragraph([_text('Last line.')]),
        ]),
      );
      editor.review!.show(focus: 'c1');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Accept change'));
      await tester.pumpAndSettle();

      expect(editor.lineAt(1).text, 'Keep this part short.');
      expect(_words(tester), isEmpty);
      expect(_rail, findsNothing);
    });

    testWidgets('dismissing keeps the text and takes the drawing away', (tester) async {
      final backend = _backend([_shorter]);
      final (editor, _) = await openPage(tester, _body, backend: backend);
      backend.reviews.remove(editorPage);
      backend.revs[editorPage] = 'rev-dismissed';
      editor.review!.show(focus: 'c1');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Dismiss'));
      await tester.pumpAndSettle();

      expect(editor.lineAt(1).text, 'Keep this passage short.');
      expect(_struck(editor, 1, 'this passage'), isFalse);
      expect(_words(tester), isEmpty);
      expect(_rail, findsNothing);
    });

    testWidgets('at 200% text on a 320 px wide page nothing overflows', (tester) async {
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await _open(tester, [_suggest('this passage', 'this part, said again')]);
      final before = tester.getSize(find.text('this part, said again')).height;

      tester.view.physicalSize = const Size(320, 2000);
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      final words = tester.getRect(find.text('this part, said again'));
      expect(words.height, greaterThan(before));
      expect(words.right, lessThanOrEqualTo(320));
      expect(tester.getRect(_rail).left, greaterThanOrEqualTo(0));
      final row = tester.getRect(find.byType(LineRow).at(1));
      expect(row.bottom, greaterThanOrEqualTo(words.bottom));
    });
  });

  group('scrolling', () {
    // Every fifth line holds a suggestion whose words wrap.
    final body = _page([
      for (var index = 0; index < 120; index++)
        _paragraph([
          _text('Line $index '),
          index % 5 == 0 ? _text('old', thread: 'c$index') : _text('plain'),
        ]),
    ]);
    final threads = [
      for (var index = 0; index < 120; index += 5)
        _suggest('old', 'new words ' * 30, id: 'c$index'),
    ];

    ScrollPosition position(WidgetTester tester) =>
        Scrollable.of(tester.element(find.byType(LineRow).first)).position;

    // A row well inside what is built.
    int middle(WidgetTester tester, EditorController editor) {
      final id = tester.widget<LineRow>(find.byType(LineRow).at(6)).lineId;
      return [for (var i = 0; i < editor.lineCount; i++) editor.idAt(i)].indexOf(id);
    }

    // The first line wholly on screen.
    int firstShown(WidgetTester tester, EditorController editor) {
      final list = find.ancestor(of: find.byType(LineRow).first, matching: find.byType(ListView));
      final edge = tester.getTopLeft(list).dy;
      for (final element in find.byType(LineRow).evaluate()) {
        final top = (element.renderObject! as RenderBox).localToGlobal(Offset.zero).dy;
        if (top >= edge) return editor.document.indexOf((element.widget as LineRow).lineId);
      }
      throw StateError('No line on screen.');
    }

    testWidgets('moves the rows by exactly what is scrolled, both ways', (tester) async {
      final editor = await _open(tester, threads, body: body);
      final scroll = position(tester);
      for (final step in [
        for (var i = 0; i < 20; i++) 137.0,
        for (var i = 0; i < 20; i++) -137.0,
      ]) {
        final index = middle(tester, editor);
        final before = _top(tester, editor, index);
        scroll.jumpTo(scroll.pixels + step);
        await tester.pump();
        expect(_top(tester, editor, index), moreOrLessEquals(before - step, epsilon: 0.01));
      }
      expect(scroll.pixels, 0);
    });

    testWidgets('one arriving above the screen leaves the lines on it where they are', (
      tester,
    ) async {
      final editor = await _open(tester, const [], body: body);
      position(tester).jumpTo(1500);
      await tester.pump();
      final line = firstShown(tester, editor);
      final before = _top(tester, editor, line);

      // Not the line cut by the edge, whose new words show.
      editor.review!.threads.value = [
        for (final each in threads)
          if (int.parse(each.id.substring(1)) < line - 1) each,
      ];
      await tester.pumpAndSettle();
      // Built above the screen, so it did grow the page there.
      final words = find.descendant(
        of: find.byType(SuggestedWords, skipOffstage: false),
        matching: find.byType(Text, skipOffstage: false),
        skipOffstage: false,
      );
      expect(words, findsWidgets);
      expect(_top(tester, editor, line), moreOrLessEquals(before, epsilon: 0.01));

      editor.review!.threads.value = const [];
      await tester.pumpAndSettle();
      expect(_top(tester, editor, line), moreOrLessEquals(before, epsilon: 0.01));
    });

    testWidgets('rows stand one under the other at every text size and width', (tester) async {
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await _open(tester, threads, body: body);
      for (final (scale, width) in [(1.0, 1440.0), (2.0, 1440.0), (2.0, 700.0), (1.0, 700.0)]) {
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        tester.view.physicalSize = Size(width, 1600);
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);

        final rows = [
          for (final element in find.byType(LineRow).evaluate())
            tester.getRect(find.byWidget(element.widget)),
        ];
        expect(rows.length, greaterThan(2));
        for (var i = 1; i < rows.length; i++) {
          expect(rows[i].top, moreOrLessEquals(rows[i - 1].bottom, epsilon: 0.01));
        }
        for (final words in find.byType(SuggestedWords).evaluate()) {
          final drawn = tester.getRect(find.byWidget(words.widget));
          expect(rows.any((row) => row.top <= drawn.top && row.bottom >= drawn.bottom), isTrue);
        }
      }
    });
  });

  group('render scope', () {
    testWidgets('typing rebuilds no suggestion, rail or row', (tester) async {
      final (editor, backend) = await openPage(tester, _body, backend: _backend([_shorter]));
      await caret(tester, editor, 1, 24);
      final reads = backend.docReads.length;

      final counts = BuildCounts()..start();
      await typeAsPlatform(tester, 'abc');
      counts.stop();

      expect(counts.of(SuggestedWords), 0);
      expect(counts.of(SuggestionRail), 0);
      expect(counts.of(LineBody), 0);
      expect(counts.of(PageBody), 0);
      expect(backend.docReads.length, reads);
    });

    testWidgets('one arriving restyles its line alone', (tester) async {
      final editor = await _open(tester, const []);
      final notified = <int, int>{};
      for (var index = 0; index < editor.lineCount; index++) {
        final controller = editor.handleOf(editor.idAt(index))!.controller!;
        controller.addListener(() => notified[index] = (notified[index] ?? 0) + 1);
      }

      final counts = BuildCounts()..start();
      editor.review!.threads.value = [_shorter];
      await tester.pump();
      counts.stop();

      expect(notified, {1: 1});
      expect(counts.of(LineBody), 0);
      expect(counts.of(PageBody), 0);
    });
  });
}
