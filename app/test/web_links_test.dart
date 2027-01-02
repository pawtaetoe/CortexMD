// Ctrl+click opens a web link in a page's text, and the pointer is a hand over one only while
// the key is held; a plain click is the text's own.
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/tiptap.dart';

const _site = 'https://example.com/a,b?q=1';

Map<String, Object?> _linked(String words, String href) => {
  'type': 'text',
  'text': words,
  'marks': [
    {
      'type': 'link',
      'attrs': {'href': href},
    },
  ],
};

// "See site now", where "site" is the link.
Map<String, Object?> _line([String href = _site]) =>
    node('paragraph', [text('See '), _linked('site', href), text(' now')]);

Map<String, Object?> _table() => node('table', [
  node('tableRow', [
    node('tableCell', [_line()]),
    node('tableCell', [p('B')]),
  ]),
]);

Future<TestGesture> _mouse(WidgetTester tester) async {
  final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
  await mouse.addPointer(location: Offset.zero);
  addTearDown(mouse.removePointer);
  return mouse;
}

MouseCursor? _cursor() => RendererBinding.instance.mouseTracker.debugDeviceActiveCursor(1);

// The middle of the characters from `start` to `end` in the page's first line.
Offset _inLine(WidgetTester tester, int start, int end) {
  final render = tester
      .state<EditableTextState>(
        find.descendant(of: find.byType(LineRow).first, matching: find.byType(EditableText)),
      )
      .renderEditable;
  final box = render.getBoxesForSelection(TextSelection(baseOffset: start, extentOffset: end));
  return render.localToGlobal(box.first.toRect().center);
}

// The same in the table cell that holds the link.
Offset _inCell(WidgetTester tester, int start, int end) {
  final paragraph = tester.renderObject<RenderParagraph>(
    find.textContaining('See site now', findRichText: true).last,
  );
  final box = paragraph.getBoxesForSelection(TextSelection(baseOffset: start, extentOffset: end));
  return paragraph.localToGlobal(box.first.toRect().center);
}

Future<void> _click(WidgetTester tester, Offset at, {bool held = true}) async {
  if (held) await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.tapAt(at, kind: PointerDeviceKind.mouse);
  await tester.pumpAndSettle();
  if (held) await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

void main() {
  group('a link in a line', () {
    testDesktop('opens on Ctrl+click, and the caret stays', (tester) async {
      final (editor, backend) = await openPage(tester, doc([_line(), p('second')]));
      await caret(tester, editor, 1, 3);
      await _click(tester, _inLine(tester, 4, 8));
      expect(backend.openedLinks, [_site]);
      expect(editor.selection!.extent.line, editor.idAt(1));
      expect(editor.selection!.extent.offset, 3);
    });

    testDesktop('opens from the right half of its last letter', (tester) async {
      final (_, backend) = await openPage(tester, doc([_line()]));
      final last = _inLine(tester, 7, 8);
      await _click(tester, last + const Offset(2, 0));
      expect(backend.openedLinks, [_site]);
    });

    testDesktop('takes the caret on a plain click', (tester) async {
      final (editor, backend) = await openPage(tester, doc([_line(), p('second')]));
      await caret(tester, editor, 1, 3);
      await _click(tester, _inLine(tester, 4, 8), held: false);
      expect(backend.openedLinks, isEmpty);
      expect(editor.selection!.extent.line, editor.idAt(0));
    });

    testDesktop('leaves Ctrl+click on the words beside it, and past them, to the text', (
      tester,
    ) async {
      final (_, backend) = await openPage(
        tester,
        doc([
          node('paragraph', [text('See '), _linked('site', _site)]),
        ]),
      );
      await _click(tester, _inLine(tester, 0, 3));
      await _click(tester, _inLine(tester, 7, 8) + const Offset(80, 0));
      expect(backend.openedLinks, isEmpty);
    });

    testDesktop('opens in a page that can’t be edited', (tester) async {
      final (_, backend) = await openPage(
        tester,
        doc([_line()]),
        backend: FakeBackend()..readOnly = true,
      );
      await _click(tester, _inLine(tester, 4, 8));
      expect(backend.openedLinks, [_site]);
    });

    testDesktop('shows the hand only while the key is held', (tester) async {
      await openPage(tester, doc([_line()]));
      final mouse = await _mouse(tester);
      await mouse.moveTo(_inLine(tester, 4, 8));
      await tester.pumpAndSettle();
      expect(_cursor(), SystemMouseCursors.text);

      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
      expect(_cursor(), SystemMouseCursors.click);

      await mouse.moveTo(_inLine(tester, 0, 3));
      await tester.pumpAndSettle();
      expect(_cursor(), SystemMouseCursors.text);

      await mouse.moveTo(_inLine(tester, 4, 8));
      await tester.pumpAndSettle();
      expect(_cursor(), SystemMouseCursors.click);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
      expect(_cursor(), SystemMouseCursors.text);
    });
  });

  for (final href in ['file:///etc/passwd', 'Other page.md', 'javascript:alert(1)']) {
    testDesktop('$href is not opened', (tester) async {
      final (_, backend) = await openPage(tester, doc([_line(href)]));
      await _click(tester, _inLine(tester, 4, 8));
      expect(backend.openedLinks, isEmpty);
    });
  }

  testDesktop('a mail link opens', (tester) async {
    final (_, backend) = await openPage(tester, doc([_line('mailto:me@example.com')]));
    await _click(tester, _inLine(tester, 4, 8));
    expect(backend.openedLinks, ['mailto:me@example.com']);
  });

  testDesktop('a link in a table’s cell opens without editing the cell', (tester) async {
    final (_, backend) = await openPage(tester, doc([_table()]));
    final mouse = await _mouse(tester);
    await mouse.moveTo(_inCell(tester, 4, 8));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(_cursor(), SystemMouseCursors.click);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(_cursor(), SystemMouseCursors.text);

    final field = find.descendant(of: find.byType(LineRow), matching: find.byType(TextField));
    await _click(tester, _inCell(tester, 4, 8));
    expect(backend.openedLinks, [_site]);
    expect(field, findsNothing);

    await _click(tester, _inCell(tester, 4, 8), held: false);
    expect(backend.openedLinks, [_site]);
    expect(field, findsOneWidget);
  });

  testDesktop('where nothing can open it, the link is copied', (tester) async {
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (
      call,
    ) async {
      if (call.method == 'Clipboard.setData') copied = (call.arguments as Map)['text'] as String;
      return null;
    });
    final backend = FakeBackend()
      ..webLinkRefusal = const BridgeError(code: 'UNSUPPORTED', message: 'No.');
    await openPage(tester, doc([_line()]), backend: backend);
    await _click(tester, _inLine(tester, 4, 8));
    expect(copied, _site);
    expect(find.textContaining('Link copied'), findsOneWidget);
  });
}
