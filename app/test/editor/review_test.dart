// Review threads on a page, read-only and comment-only pages, and files pasted in.
import 'dart:async';
import 'dart:io';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/image_files.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/block_handle.dart';
import 'package:cortexmd/src/editor/widgets/format_toolbar.dart';
import 'package:cortexmd/src/editor/review.dart';
import 'package:cortexmd/src/editor/model/inline.dart';
import 'package:cortexmd/src/editor/widgets/inline_look.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/hands.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/editor/widgets/thread_margin.dart';
import 'package:cortexmd/src/editor/widgets/threads_panel.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/rust/api/sharing.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';

Map<String, Object?> _text(String text, [String? thread]) => {
  'type': 'text',
  'text': text,
  if (thread != null)
    'marks': [
      {
        'type': 'reviewHighlight',
        'attrs': {'commentId': thread},
      },
    ],
};

// A page of three paragraphs; the second holds thread c1's passage.
final _body = {
  'type': 'doc',
  'content': [
    {
      'type': 'paragraph',
      'content': [_text('First line.')],
    },
    {
      'type': 'paragraph',
      'content': [_text('Keep '), _text('this passage', 'c1'), _text(' short.')],
    },
    {
      'type': 'paragraph',
      'content': [_text('Last line.')],
    },
  ],
};

const _thread = ReviewThread(
  id: 'c1',
  title: '“this passage”',
  comments: [
    ThreadComment(id: 'm1', writer: 'Agent', text: 'Shorter, perhaps?'),
    ThreadComment(id: 'm2', writer: 'Ada', text: 'Agreed.'),
  ],
  onPage: false,
);

FakeBackend _reviewed({PageRights? rights}) {
  final backend = FakeBackend();
  backend.reviews[editorPage] = 'review';
  backend.threads['review'] = [_thread];
  if (rights != null) backend.rights[editorPage] = rights;
  return backend;
}

// The middle of `text` in line `index` on screen.
Offset _over(WidgetTester tester, EditorController editor, int index, int offset) {
  final render = editor.handleOf(editor.idAt(index))!.render!;
  final caret = render.getLocalRectForCaret(TextPosition(offset: offset));
  return render.localToGlobal(caret.center + const Offset(2, 0));
}

void main() {
  testWidgets('a thread opens from its mark, with its comments by writer', (tester) async {
    final (editor, _) = await openPage(tester, _body, backend: _reviewed());
    expect(find.text('1 comment'), findsOneWidget);

    await tester.tapAt(_over(tester, editor, 1, 7));
    await tester.pumpAndSettle();

    expect(find.byType(ThreadCard), findsOneWidget);
    expect(find.text('“this passage”'), findsOneWidget);
    expect(find.text('Your agent'), findsOneWidget);
    expect(find.text('Shorter, perhaps?'), findsOneWidget);
    expect(find.text('Agreed.'), findsOneWidget);
  });

  testWidgets('on a page the user shares, the agent may be another’s', (tester) async {
    final backend = _reviewed()..marks = [const SharedMark(path: editorPage, people: 1, links: 0)];
    final (editor, _) = await openPage(tester, _body, backend: backend);
    editor.review!.show();
    await tester.pumpAndSettle();
    expect(find.text('An agent'), findsOneWidget);
    expect(find.text('Your agent'), findsNothing);
    expect(find.bySemanticsLabel(RegExp('Your agent')), findsNothing);
  });

  testWidgets('a phone’s comments open at the thread asked for, however far down', (tester) async {
    final backend = _reviewed();
    backend.threads['review'] = [
      for (var at = 1; at <= 30; at++)
        ReviewThread(
          id: 'c$at',
          title: '“passage $at”',
          comments: [ThreadComment(id: 'm$at', writer: 'Ada', text: 'Comment $at')],
          onPage: false,
        ),
    ];
    await openPage(tester, _body, backend: backend);
    tester.view.physicalSize = const Size(390, 844);
    await tester.pumpAndSettle();
    final editor = tester.widget<LineRow>(find.byType(LineRow).first).editor;

    for (final id in ['c25', 'c3']) {
      editor.review!.show(focus: id);
      await tester.pumpAndSettle();
      final card = find.byWidgetPredicate((widget) => widget is ThreadCard && widget.focused);
      expect(tester.widget<ThreadCard>(card).thread.id, id);
      final list = find.ancestor(of: card, matching: find.byType(Scrollable)).first;
      final seen = tester.getRect(list);
      expect(tester.getRect(card).top, greaterThanOrEqualTo(seen.top), reason: id);
      expect(tester.getRect(card).bottom, lessThanOrEqualTo(seen.bottom), reason: id);
    }
  });

  testWidgets('an agent’s thread and a person’s look and read differently', (tester) async {
    const person = ReviewThread(
      id: 'c2',
      title: '“Last”',
      comments: [ThreadComment(id: 'm3', writer: 'User', text: 'Why last?')],
      onPage: true,
    );
    const suggestion = ReviewThread(
      id: 'c1',
      title: '“this passage”',
      change: ProposedChange(old: 'this passage', new_: 'this part'),
      comments: [ThreadComment(id: 'm1', writer: 'Agent', text: 'Shorter.')],
      onPage: true,
    );
    final body = {
      'type': 'doc',
      'content': [
        {
          'type': 'paragraph',
          'content': [_text('this passage', 'c1')],
        },
        {
          'type': 'paragraph',
          'content': [_text('Last', 'c2')],
        },
      ],
    };
    final backend = _reviewed()..threads['review'] = [suggestion, person];
    final (editor, _) = await openPage(tester, body, backend: backend);

    // In the page: the wash and dots for the agent, Selected and a solid line for a person.
    final context = tester.element(find.byType(ThreadIcon).first);
    final palette = Palette.of(context);
    TextStyle range(String id) =>
        const NoteInlineLook().markStyle(tester.element(find.byType(LineRow).first), [
          Mark('reviewHighlight', {'commentId': id}),
        ]);
    expect(range('c1').decorationStyle, TextDecorationStyle.dotted);
    expect(range('c1').backgroundColor, palette.agentWash);
    expect(range('c2').decoration, TextDecoration.underline);
    expect(range('c2').decorationStyle, isNull);
    expect(range('c2').backgroundColor, palette.selected);

    Finder inMargin(Type mark) =>
        find.descendant(of: find.byType(ThreadIcon), matching: find.byType(mark));
    expect(inMargin(AgentMark), findsOneWidget);
    expect(inMargin(PersonMark), findsOneWidget);

    editor.review!.show();
    await tester.pumpAndSettle();
    Finder inCard(String id, Finder matching) => find.descendant(
      of: find.byWidgetPredicate((each) => each is ThreadCard && each.thread.id == id),
      matching: matching,
    );
    expect(inCard('c1', find.text('Your agent')), findsOneWidget);
    expect(inCard('c1', find.byType(AgentMark)), findsOneWidget);
    expect(inCard('c1', find.text('Accept change')), findsOneWidget);
    expect(inCard('c1', find.text('Dismiss')), findsOneWidget);
    expect(inCard('c2', find.text('You')), findsOneWidget);
    expect(inCard('c2', find.byType(PersonMark)), findsOneWidget);
    expect(inCard('c2', find.byType(AgentMark)), findsNothing);
    expect(inCard('c2', find.text('Resolve')), findsOneWidget);
    Finder rail(String id) => inCard(
      id,
      find.byWidgetPredicate((each) => each is CustomPaint && each.painter is AgentRailPainter),
    );
    expect(rail('c1'), findsOneWidget);
    expect(rail('c2'), findsNothing);
    final words = tester.widget<SelectableText>(
      inCard('c1', find.widgetWithText(SelectableText, 'Shorter.')),
    );
    expect(words.style!.fontFamily, Font.mono);
    expect(words.style!.color, palette.agent);

    await tester.tap(find.text('Accept change'));
    await tester.pumpAndSettle();
    expect(backend.threadOps, ['accept $editorPage c1']);
  });

  testWidgets('a reply and a resolve each go through app-core from the saved rev', (tester) async {
    final backend = _reviewed();
    final (editor, _) = await openPage(tester, _body, backend: backend);
    editor.review!.show();
    await tester.pumpAndSettle();

    await tester.enterText(find.widgetWithText(TextField, 'Reply'), 'Done.');
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(LabelButton, 'Reply'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Resolve'));
    await tester.pumpAndSettle();

    expect(backend.threadOps, ['reply $editorPage c1: Done.', 'resolve $editorPage c1']);
  });

  testWidgets('a failed answer says why in the panel', (tester) async {
    final backend = _reviewed()..failNext = 'The page changed meanwhile.';
    final (editor, _) = await openPage(tester, _body, backend: backend);
    editor.review!.show();
    await tester.pumpAndSettle();

    await tester.tap(find.text('Resolve'));
    await tester.pumpAndSettle();

    expect(find.text('The page changed meanwhile.'), findsOneWidget);
    expect(backend.threadOps, isEmpty);
  });

  testWidgets('comment-only: no edits, but a passage can be commented on', (tester) async {
    final backend = _reviewed(
      rights: const PageRights(access: EditAccess.comment, startsThreads: true),
    );
    final (editor, _) = await openPage(tester, _body, backend: backend);
    expect(editor.editable, isFalse);
    expect(find.byType(BlockHandle), findsNothing);

    // Typing and Enter change nothing.
    await caret(tester, editor, 0, 5);
    await press(tester, LogicalKeyboardKey.enter);
    expect(editor.lineCount, 3);

    final first = editor.idAt(0);
    editor.setSelection(DocSelection(DocPosition(first, 0), DocPosition(first, 5)));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Bold (Ctrl+B)'), findsNothing);
    await tester.tap(find.byTooltip('Comment'));
    await tester.pumpAndSettle();
    expect(find.text('“First”'), findsOneWidget);

    await tester.enterText(find.byType(EditableText).last, 'Why first?');
    await tester.tap(find.text('Comment').last);
    await tester.pumpAndSettle();

    expect(backend.threadOps, ['start $editorPage First: Why first?']);
    expect(find.byType(ThreadCard), findsOneWidget);
  });

  testWidgets('Cancel and close ask before a new comment’s words are lost', (tester) async {
    final backend = _reviewed(
      rights: const PageRights(access: EditAccess.comment, startsThreads: true),
    );
    final (editor, _) = await openPage(tester, _body, backend: backend);
    final first = editor.idAt(0);
    editor.setSelection(DocSelection(DocPosition(first, 0), DocPosition(first, 5)));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Comment'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(EditableText).last, 'Why first?');

    final close = find.descendant(
      of: find.byType(ThreadsPanel),
      matching: find.byIcon(AppIcons.close),
    );
    for (final leave in [find.text('Cancel'), close]) {
      await tester.tap(leave);
      await tester.pumpAndSettle();
      expect(find.text('Discard what you typed?'), findsOneWidget);
      await tester.tap(find.text('Keep editing'));
      await tester.pumpAndSettle();
      expect(find.text('Why first?'), findsOneWidget);
    }
    await tester.tap(close);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard'));
    await tester.pumpAndSettle();
    expect(find.text('Why first?'), findsNothing);
    expect(backend.threadOps, isEmpty);
  });

  testWidgets('code and page links can not be commented on, as their words may be elsewhere', (
    tester,
  ) async {
    final (editor, _) = await openPage(tester, {
      'type': 'doc',
      'content': [
        {
          'type': 'paragraph',
          'content': [
            _text('The plan: '),
            {
              'type': 'text',
              'text': 'plan',
              'marks': [
                {'type': 'code'},
              ],
            },
            _text(' and '),
            {
              'type': 'wikilink',
              'attrs': {'target': 'plan', 'alias': null},
            },
            _text(' now.'),
          ],
        },
      ],
    }, backend: _reviewed());
    final line = editor.idAt(0);
    for (final (from, to, passage) in [(4, 8, 'plan'), (10, 14, null), (15, 24, null)]) {
      editor.setSelection(DocSelection(DocPosition(line, from), DocPosition(line, to)));
      expect(editor.selectedPassage(), passage);
    }
  });

  testWidgets('a line with a thread shows its icon in the margin, which opens it', (tester) async {
    await openPage(tester, _body, backend: _reviewed());
    expect(find.byType(ThreadIcon), findsOneWidget);
    // The mark's hand is read out after the action.
    expect(find.bySemanticsLabel('Open comment on “this passage”\nYour agent'), findsOneWidget);

    await tester.tap(find.byType(ThreadIcon));
    await tester.pumpAndSettle();
    expect(find.byType(ThreadCard), findsOneWidget);
  });

  testWidgets('Alt+↓ and Alt+↑ step through the threads from the caret, wrapping', (tester) async {
    final backend = _reviewed();
    backend.threads['review'] = [
      _thread,
      const ReviewThread(id: 'c2', title: '“line”', comments: [], onPage: false),
    ];
    final body = {
      'type': 'doc',
      'content': [
        ...(_body['content']! as List).take(2),
        {
          'type': 'paragraph',
          'content': [_text('Last '), _text('line', 'c2'), _text('.')],
        },
      ],
    };
    final (editor, _) = await openPage(tester, body, backend: backend);
    expect(find.byType(ThreadIcon), findsNWidgets(2));
    await caret(tester, editor, 0, 2);
    final review = editor.review!;
    (String?, int, int) shown() {
      final selection = editor.selection!;
      final open = review.view.value;
      return (
        open is ThreadsOpen ? open.focus : null,
        editor.document.indexOf(selection.base.line),
        selection.extent.offset,
      );
    }

    final counts = BuildCounts()..start();
    await press(tester, LogicalKeyboardKey.arrowDown, alt: true);
    counts.stop();
    expect(shown(), ('c1', 1, 17));
    expect(counts.of(LineBody), 0);
    expect(counts.of(PageBody), 0);
    await press(tester, LogicalKeyboardKey.arrowDown, alt: true);
    expect(shown(), ('c2', 2, 9));
    await press(tester, LogicalKeyboardKey.arrowDown, alt: true);
    expect(shown(), ('c1', 1, 17));
    await press(tester, LogicalKeyboardKey.arrowUp, alt: true);
    expect(shown(), ('c2', 2, 9));
  });

  testWidgets('your own comment can be deleted, once confirmed', (tester) async {
    final backend = _reviewed(
      rights: const PageRights(access: EditAccess.comment, startsThreads: true),
    )..paired = true;
    backend.threads['review'] = [
      const ReviewThread(
        id: 'c1',
        title: '“this passage”',
        comments: [
          ThreadComment(id: 'm3', writer: 'grace', text: 'Shorter, perhaps?'),
          ThreadComment(id: 'm4', writer: 'ada', text: 'Agreed.'),
        ],
        onPage: false,
      ),
    ];
    final (editor, _) = await openPage(tester, _body, backend: backend);
    editor.review!.show();
    await tester.pumpAndSettle();

    // Only ada's own comment offers Delete.
    final delete = find.bySemanticsLabel('Delete your comment');
    expect(delete, findsOneWidget);
    await tester.tap(delete);
    await tester.pumpAndSettle();
    expect(find.text('Delete your comment?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(backend.threadOps, isEmpty);

    await tester.tap(delete);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    expect(backend.threadOps, ['delete $editorPage c1 m4']);
    expect(find.text('Comment deleted.'), findsOneWidget);
  });

  testWidgets('read-only: selection and copy only', (tester) async {
    final clipboard = FakeClipboard(tester);
    final backend = _reviewed(
      rights: const PageRights(access: EditAccess.read, startsThreads: false),
    );
    final (editor, _) = await openPage(tester, _body, backend: backend);
    final first = editor.idAt(0);
    editor.setSelection(DocSelection(DocPosition(first, 0), DocPosition(first, 5)));
    await tester.pumpAndSettle();

    expect(find.byType(ToolbarCard), findsNothing);
    await press(tester, LogicalKeyboardKey.keyC, control: true);
    expect(clipboard.text, isNotNull);
    await press(tester, LogicalKeyboardKey.backspace);
    expect(bodyOf(editor), _body);
  });

  group('render scope', () {
    testWidgets('opening the comments rebuilds no line, toolbar or page', (tester) async {
      final (editor, _) = await openPage(tester, _body, backend: _reviewed());

      final counts = BuildCounts()..start();
      editor.review!.show(focus: 'c1');
      await tester.pumpAndSettle();
      counts.stop();

      expect(find.byType(ThreadCard), findsOneWidget);
      expect(counts.of(ThreadsPanel), greaterThan(0));
      expect(counts.of(LineBody), 0);
      expect(counts.of(LineRow), 0);
      expect(counts.of(ToolbarCard), 0);
      expect(counts.of(PageBody), 0);
    });

    testWidgets('hovering a mark restyles its line alone', (tester) async {
      final (editor, _) = await openPage(tester, _body, backend: _reviewed());
      final notified = <int, int>{};
      for (var index = 0; index < editor.lineCount; index++) {
        final controller = editor.handleOf(editor.idAt(index))!.controller!;
        controller.addListener(() => notified[index] = (notified[index] ?? 0) + 1);
      }

      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      addTearDown(mouse.removePointer);
      await mouse.addPointer(location: _over(tester, editor, 0, 2));
      await tester.pump();
      final counts = BuildCounts()..start();
      await mouse.moveTo(_over(tester, editor, 1, 7));
      await tester.pump();
      counts.stop();

      expect(editor.review!.hovered.value, 'c1');
      expect(notified, {1: 1});
      expect(counts.of(LineBody), 0);
      expect(counts.of(PageBody), 0);
      expect(counts.of(ThreadsPanel), 0);
    });
  });

  group('embeds', () {
    Map<String, Object?> embedded(String src) => {
      'type': 'doc',
      'content': [
        {
          'type': 'fileEmbed',
          'attrs': {'src': src, 'name': null},
        },
      ],
    };

    testWidgets('a missing file is looked up again once the vault changes', (tester) async {
      final backend = FakeBackend();
      await openPage(tester, embedded('late.txt'), backend: backend);
      expect(find.text('File not found'), findsOneWidget);

      backend.attachments['late.txt'] = Attachment(
        path: '/vault/late.txt',
        size: BigInt.from(2048),
      );
      backend.eventSink.add(const AppEvent(name: 'vault-changed', payload: '["late.txt"]'));
      await tester.pumpAndSettle();

      expect(find.text('File not found'), findsNothing);
      expect(find.text('2 KB'), findsOneWidget);
    });

    testWidgets('a PDF shows its first page over its name and size', (tester) async {
      final backend = FakeBackend();
      backend.attachments['paper.pdf'] = Attachment(
        path: '/vault/paper.pdf',
        size: BigInt.from(4096),
      );
      await openPage(tester, embedded('paper.pdf'), backend: backend);

      expect(backend.pdfReads, ['/vault/paper.pdf']);
      expect(find.bySemanticsLabel(RegExp('^First page of paper.pdf')), findsOneWidget);
      expect(find.text('PDF · 4 KB'), findsOneWidget);
    });

    testWidgets('an SVG shows as a picture, drawn by flutter_svg', (tester) async {
      final dir = Directory.systemTemp.createTempSync('svg-embed');
      addTearDown(() => dir.deleteSync(recursive: true));
      final logo = File('${dir.path}/logo.svg')
        ..writeAsStringSync(
          '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60">'
          '<rect width="120" height="60" fill="#3a6"/></svg>',
        );
      final backend = FakeBackend();
      backend.attachments['logo.svg'] = Attachment(
        path: logo.path,
        size: BigInt.from(2048),
        width: 120,
        height: 60,
      );
      await openPage(tester, embedded('logo.svg'), backend: backend);
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 200)));
      await tester.pumpAndSettle();

      expect(find.byType(SvgPicture), findsOneWidget);
      expect(find.bySemanticsLabel('logo.svg'), findsOneWidget);
      expect(find.text('2 KB'), findsNothing);
      expect(find.text('This image can’t be shown'), findsNothing);
    });

    testWidgets('an AVIF shows as a picture', (tester) async {
      final backend = FakeBackend();
      backend.attachments['photo.AVIF'] = Attachment(
        path: '/vault/photo.AVIF',
        size: BigInt.from(2048),
        width: 400,
        height: 300,
      );
      await openPage(tester, embedded('photo.AVIF'), backend: backend);

      expect(find.byType(Image), findsOneWidget);
      expect(find.bySemanticsLabel('photo.AVIF'), findsOneWidget);
      expect(find.text('2 KB'), findsNothing);
    });

    test('pasted and dropped SVG and AVIF files count as images', () {
      for (final name in ['logo.svg', 'Photo.AVIF', '/home/me/art/diagram.SVG', 'shot.png']) {
        expect(isImageFile(name), isTrue, reason: name);
      }
      for (final name in ['notes.txt', 'svg', 'archive.svg.zip', 'paper.pdf']) {
        expect(isImageFile(name), isFalse, reason: name);
      }
    });
  });

  group('files', () {
    testWidgets('a pasted clipboard image is stored with its embed', (tester) async {
      FakeClipboard(tester);
      final backend = FakeBackend()
        ..clipboardPng = Uint8List.fromList([1, 2, 3])
        ..fileGate = Completer<void>();
      final (editor, _) = await openPage(tester, _body, backend: backend);
      await caret(tester, editor, 0, 3);

      await press(tester, LogicalKeyboardKey.keyV, control: true);
      await tester.pump();
      expect(find.text('Adding the pasted image…'), findsOneWidget);

      backend.fileGate!.complete();
      await tester.pumpAndSettle();
      expect(find.text('Adding the pasted image…'), findsNothing);
      expect(backend.imports, [(editorPage, 'rev-0', null, null, 3)]);
    });

    testWidgets('an image a phone keyboard inserts is stored in its own format', (tester) async {
      final backend = FakeBackend();
      final (editor, _) = await openPage(tester, _body, backend: backend);
      await caret(tester, editor, 0, 3);

      final line = tester.widget<EditableText>(
        find.descendant(of: find.byType(LineRow).first, matching: find.byType(EditableText)),
      );
      final insert = line.contentInsertionConfiguration!;
      expect(insert.allowedMimeTypes, contains('image/gif'));
      insert.onContentInserted(
        KeyboardInsertedContent(
          mimeType: 'image/gif',
          uri: 'content://keyboard/1',
          data: Uint8List.fromList([7, 8]),
        ),
      );
      // Anything else a keyboard sends is left out.
      insert.onContentInserted(
        const KeyboardInsertedContent(mimeType: 'video/mp4', uri: 'content://keyboard/2'),
      );
      await tester.pumpAndSettle();
      expect(backend.imports, [(editorPage, 'rev-0', null, 'Pasted image.gif', 2)]);
    });

    testWidgets('an SVG or AVIF a phone keyboard inserts keeps its format', (tester) async {
      final backend = FakeBackend();
      final (editor, _) = await openPage(tester, _body, backend: backend);
      await caret(tester, editor, 0, 3);

      final line = tester.widget<EditableText>(
        find.descendant(of: find.byType(LineRow).first, matching: find.byType(EditableText)),
      );
      final insert = line.contentInsertionConfiguration!;
      expect(insert.allowedMimeTypes, containsAll(['image/svg+xml', 'image/avif']));
      insert.onContentInserted(
        KeyboardInsertedContent(
          mimeType: 'image/svg+xml',
          uri: 'content://keyboard/1',
          data: Uint8List.fromList([1, 2, 3]),
        ),
      );
      await tester.pumpAndSettle();
      insert.onContentInserted(
        KeyboardInsertedContent(
          mimeType: 'image/avif',
          uri: 'content://keyboard/2',
          data: Uint8List.fromList([4, 5]),
        ),
      );
      await tester.pumpAndSettle();
      expect(backend.imports, [
        (editorPage, 'rev-0', null, 'Pasted image.svg', 3),
        (editorPage, 'rev-0', null, 'Pasted image.avif', 2),
      ]);
    });

    testWidgets('a failed import says why and can be dismissed', (tester) async {
      FakeClipboard(tester);
      final backend = FakeBackend()
        ..clipboardPng = Uint8List.fromList([1])
        ..failNext = 'The vault is read-only.';
      final (editor, _) = await openPage(tester, _body, backend: backend);
      await caret(tester, editor, 0, 3);

      await press(tester, LogicalKeyboardKey.keyV, control: true);
      await tester.pumpAndSettle();
      expect(find.text('Couldn’t add the pasted image. The vault is read-only.'), findsOneWidget);

      await tester.tap(find.byIcon(AppIcons.close).last);
      await tester.pumpAndSettle();
      expect(find.textContaining('Couldn’t add'), findsNothing);
    });
  });
}
