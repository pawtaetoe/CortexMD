// The reader's place while the page changes above it: another version of the page (an agent's
// suggestion, an outside write, an answered thread) replaces every row. A drag or fling under
// way goes on.
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/page.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';

typedef _Json = Map<String, Object?>;

_Json _line(String text, {String? thread}) => {
  'type': 'paragraph',
  'content': [
    {'type': 'text', 'text': '$text '},
    {
      'type': 'text',
      'text': 'passage',
      if (thread != null)
        'marks': [
          {
            'type': 'reviewHighlight',
            'attrs': {'commentId': thread},
          },
        ],
    },
  ],
};

// `count` lines of uneven height, those of `suggested` holding a suggestion's passage.
List<_Json> _lines(int count, {Set<int> suggested = const {}}) => [
  for (var at = 0; at < count; at++)
    _line('Line $at${' and more' * (at % 7 * 8)}', thread: suggested.contains(at) ? 'c$at' : null),
];

List<ReviewThread> _suggestions(Set<int> lines) => [
  for (final at in lines)
    ReviewThread(
      id: 'c$at',
      title: 'passage',
      change: ProposedChange(old: 'passage', new_: 'new words ' * 60),
      comments: const [ThreadComment(id: 'm1', writer: 'Agent', text: 'Why so.')],
      onPage: true,
    ),
];

_Json _page(List<_Json> lines) => {'type': 'doc', 'content': lines};

FakeBackend _backend([Set<int> suggested = const {}]) => FakeBackend()
  ..reviews[editorPage] = 'review'
  ..threads['review'] = _suggestions(suggested);

// Another app or an agent writes the note.
void _write(FakeBackend backend, List<_Json> lines, {Set<int> suggested = const {}}) {
  backend
    ..bodies[editorPage] = jsonEncode(_page(lines))
    ..revs[editorPage] = 'rev-out'
    ..reviews[editorPage] = 'review-out'
    ..threads['review-out'] = _suggestions(suggested)
    ..eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([editorPage])));
}

ScrollPosition _position(WidgetTester tester) =>
    Scrollable.of(tester.element(find.byType(LineRow).first)).position;

double _edge(WidgetTester tester) =>
    (_position(tester).context.storageContext.findRenderObject()! as RenderBox)
        .localToGlobal(Offset.zero)
        .dy;

Future<void> _scrollTo(WidgetTester tester, double pixels) async {
  _position(tester).jumpTo(pixels);
  await tester.pumpAndSettle();
}

// Where the line starting with `words` stands on screen; null while it isn't built.
double? _top(EditorController editor, String words) {
  for (var at = 0; at < editor.lineCount; at++) {
    if (!editor.lineAt(at).text.startsWith('$words ')) continue;
    return editor.handleOf(editor.idAt(at))?.render?.localToGlobal(Offset.zero).dy;
  }
  return null;
}

// The number of the first line whose top is on screen.
int _firstShown(WidgetTester tester, EditorController editor) {
  final edge = _edge(tester);
  for (var at = 0; at < editor.lineCount; at++) {
    final top = editor.handleOf(editor.idAt(at))?.render?.localToGlobal(Offset.zero).dy;
    if (top != null && top >= edge) return int.parse(editor.lineAt(at).text.split(' ')[1]);
  }
  throw StateError('No line on screen.');
}

Matcher _near(double value) => moreOrLessEquals(value, epsilon: 0.01);

void main() {
  group('another version of the page', () {
    testWidgets('suggestions arriving above leave the screen still in every frame', (tester) async {
      final (editor, backend) = await openPage(tester, _page(_lines(120)), backend: _backend());
      await _scrollTo(tester, 1500);
      final shown = _firstShown(tester, editor);
      final before = _top(editor, 'Line $shown')!;
      final generation = editor.generation;
      final above = {shown - 2, shown - 3};

      _write(backend, _lines(120, suggested: above), suggested: above);
      for (var frame = 0; frame < 5; frame++) {
        await tester.pump(const Duration(milliseconds: 16));
        expect(_top(editor, 'Line $shown'), _near(before));
      }

      expect(editor.generation, greaterThan(generation));
      expect(_position(tester).pixels, greaterThan(1550));
    });

    testWidgets('a suggestion dismissed above leaves the screen still', (tester) async {
      final (editor, backend) = await openPage(
        tester,
        _page(_lines(120, suggested: {10})),
        backend: _backend({10}),
      );
      while (_top(editor, 'Line 12') == null) {
        await _scrollTo(tester, _position(tester).pixels + 100);
      }
      await _scrollTo(
        tester,
        _position(tester).pixels + _top(editor, 'Line 12')! - _edge(tester) - 10,
      );
      expect(_firstShown(tester, editor), 12);
      final before = _top(editor, 'Line 12')!;
      final pixels = _position(tester).pixels;
      final read = await backend.readPage(editorPage);
      final body = jsonEncode(_page(_lines(120)));
      backend.threads['answered'] = const [];
      backend.answerThreads = (path) => PageDoc(
        path: path,
        title: read.title,
        note: NoteBase(
          frontmatter: read.note.frontmatter,
          body: body,
          review: 'answered',
          rev: 'rev-answered',
          properties: read.note.properties,
        ),
        docJson: body,
      );

      await editor.review!.resolve('c10');
      await tester.pumpAndSettle();

      expect(editor.review!.threads.value, isEmpty);
      expect(_position(tester).pixels, lessThan(pixels - 50));
      expect(_top(editor, 'Line 12'), _near(before));
    });

    for (final (name, change) in <(String, List<_Json> Function(List<_Json>))>[
      ('one line added', (lines) => [_line('New'), ...lines]),
      ('600 lines added', (lines) => [for (var n = 0; n < 600; n++) _line('New $n'), ...lines]),
      ('lines removed', (lines) => lines.sublist(8)),
      (
        'lines added and removed',
        (lines) => [_line('New a'), _line('New b'), ...lines.sublist(1, 5), ...lines.sublist(6)],
      ),
    ]) {
      testWidgets('$name above leaves the screen still', (tester) async {
        final (editor, backend) = await openPage(tester, _page(_lines(120)), backend: _backend());
        await _scrollTo(tester, 1500);
        final shown = 'Line ${_firstShown(tester, editor)}';
        final before = _top(editor, shown)!;

        _write(backend, change(_lines(120)));
        await tester.pumpAndSettle();

        expect(tester.takeException(), isNull);
        expect(_top(editor, shown), _near(before));
      });
    }

    testWidgets('most of the page above removed leaves the screen still', (tester) async {
      final (editor, backend) = await openPage(tester, _page(_lines(400)), backend: _backend());
      await _scrollTo(tester, 9000);
      final shown = _firstShown(tester, editor);
      final before = _top(editor, 'Line $shown')!;

      _write(backend, _lines(400).sublist(shown - 40));
      await tester.pumpAndSettle();

      expect(_top(editor, 'Line $shown'), _near(before));
    });

    testWidgets('the first line on screen removed, the one after it stays', (tester) async {
      final (editor, backend) = await openPage(tester, _page(_lines(120)), backend: _backend());
      await _scrollTo(tester, 1500);
      final gone = _firstShown(tester, editor);
      final before = _top(editor, 'Line ${gone + 1}')!;

      _write(backend, [_line('New'), ..._lines(120)..removeAt(gone)]);
      await tester.pumpAndSettle();

      expect(_top(editor, 'Line ${gone + 1}'), _near(before));
    });

    testWidgets('at the top of the page, lines added there show', (tester) async {
      final (editor, backend) = await openPage(tester, _page(_lines(120)), backend: _backend());

      _write(backend, [_line('New'), ..._lines(120)]);
      await tester.pumpAndSettle();

      expect(_position(tester).pixels, 0);
      expect(_top(editor, 'New'), isNotNull);
    });

    testWidgets('at the end of the page, its last line stays', (tester) async {
      final (editor, backend) = await openPage(tester, _page(_lines(120)), backend: _backend());
      while (_position(tester).extentAfter > 0) {
        await _scrollTo(tester, _position(tester).maxScrollExtent);
      }
      final before = _top(editor, 'Line 119')!;

      _write(backend, [_line('New a'), _line('New b'), ..._lines(120)]);
      await tester.pumpAndSettle();

      expect(_top(editor, 'Line 119'), _near(before));
      expect(_position(tester).extentAfter, _near(0));
    });

    testWidgets('a page cut short below the reader scrolls no further than its end', (
      tester,
    ) async {
      final (editor, backend) = await openPage(tester, _page(_lines(120)), backend: _backend());
      await _scrollTo(tester, 1500);
      final shown = _firstShown(tester, editor);

      _write(backend, [_line('New'), ..._lines(shown + 1)]);
      await tester.pump();
      await tester.pump();

      expect(_position(tester).extentAfter, _near(0));
      expect(_position(tester).pixels, _near(_position(tester).maxScrollExtent));
      expect(_top(editor, 'Line $shown'), isNotNull);
    });

    testWidgets('the caret stays on its line', (tester) async {
      final (editor, backend) = await openPage(tester, _page(_lines(120)), backend: _backend());
      await _scrollTo(tester, 1500);
      final shown = _firstShown(tester, editor);
      await caret(tester, editor, shown + 1, 3);
      await tester.pumpAndSettle();
      final before = _top(editor, 'Line $shown')!;

      _write(backend, [_line('New a'), _line('New b'), ..._lines(120)]);
      await tester.pumpAndSettle();

      final caretAt = editor.selection!.base;
      expect(editor.document.indexOf(caretAt.line), shown + 3);
      expect(caretAt.offset, 3);
      expect(_top(editor, 'Line $shown'), _near(before));
    });

    testWidgets('a caret left far above does not take the page to it', (tester) async {
      final (editor, backend) = await openPage(tester, _page(_lines(120)), backend: _backend());
      await caret(tester, editor, 2, 3);
      await tester.pumpAndSettle();
      await _scrollTo(tester, 2500);
      final shown = 'Line ${_firstShown(tester, editor)}';
      final before = _top(editor, shown)!;

      _write(backend, [_line('New'), ..._lines(120)]);
      await tester.pumpAndSettle();

      expect(_top(editor, shown), _near(before));
    });
  });

  group('a scroll under way', () {
    testWidgets('a finger drag goes on through a change above', (tester) async {
      final (editor, backend) = await openPage(tester, _page(_lines(120)), backend: _backend());
      await _scrollTo(tester, 1500);
      final finger = await tester.startGesture(tester.getCenter(find.byType(EditorView)));
      for (var step = 0; step < 3; step++) {
        await finger.moveBy(const Offset(0, -30));
        await tester.pump();
      }
      final pixels = _position(tester).pixels;
      expect(pixels, greaterThan(1500));
      final shown = 'Line ${_firstShown(tester, editor)}';
      final before = _top(editor, shown)!;

      _write(backend, [_line('New'), ..._lines(120)]);
      await tester.pump();
      await tester.pump();
      expect(_position(tester).pixels, greaterThan(pixels));
      expect(_top(editor, shown), _near(before));

      await finger.moveBy(const Offset(0, -40));
      await tester.pump();
      expect(_top(editor, shown), _near(before - 40));
      await finger.up();
      await tester.pumpAndSettle();
    });

    testWidgets('a finger drag goes on as a row above grows', (tester) async {
      final (editor, _) = await openPage(
        tester,
        _page(_lines(120, suggested: {for (var at = 0; at < 120; at++) at})),
        backend: _backend(),
      );
      await _scrollTo(tester, 1500);
      final finger = await tester.startGesture(tester.getCenter(find.byType(EditorView)));
      await finger.moveBy(const Offset(0, -30));
      await tester.pump();
      final first = _firstShown(tester, editor);
      final before = _top(editor, 'Line $first')!;
      final pixels = _position(tester).pixels;

      editor.review!.threads.value = _suggestions({first - 2});
      await tester.pump();
      expect(_position(tester).pixels, greaterThan(pixels + 20));
      expect(_top(editor, 'Line $first'), _near(before));

      await finger.moveBy(const Offset(0, -40));
      await tester.pump();
      expect(_top(editor, 'Line $first'), _near(before - 40));
      await finger.up();
      await tester.pumpAndSettle();
    });

    for (final (name, change) in <(String, void Function(FakeBackend, EditorController, int))>[
      ('lines put in', (backend, _, _) => _write(backend, [_line('New'), ..._lines(400)])),
      (
        'a row growing',
        (_, editor, first) => editor.review!.threads.value = _suggestions({first - 2}),
      ),
    ]) {
      testWidgets('a fling goes on through $name above', (tester) async {
        final (editor, backend) = await openPage(
          tester,
          _page(_lines(400, suggested: {for (var at = 0; at < 400; at++) at})),
          backend: _backend(),
        );
        await _scrollTo(tester, 1500);
        await tester.fling(find.byType(EditorView), const Offset(0, -200), 2000);
        await tester.pump(const Duration(milliseconds: 16));
        final before = _position(tester).pixels;

        change(backend, editor, _firstShown(tester, editor));
        await tester.pump(const Duration(milliseconds: 16));
        await tester.pump(const Duration(milliseconds: 16));
        final pixels = _position(tester).pixels;
        expect(pixels, greaterThan(before + 20));
        await tester.pumpAndSettle();
        expect(_position(tester).pixels, greaterThan(pixels + 100));
      });
    }
  });
}
