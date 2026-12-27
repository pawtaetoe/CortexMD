// Letters typed while the page's own writes run (a file put in, a block moved, a thread
// answered) stay, and are saved over the page they were typed in so app-core merges them.
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

const _typed = 'First line, and more.';
final _written = jsonEncode(doc([p('First line.'), p('Written.')]));
final _merged = jsonEncode(doc([p(_typed), p('Written.')]));

typedef _Opened = (EditorController, FakeBackend);

// Journal with its caret in the first line, and its next write held.
Future<_Opened> _open(WidgetTester tester) async {
  FakeClipboard(tester);
  final backend = FakeBackend()
    ..clipboardPng = Uint8List(3)
    ..reviews[editorPage] = 'review'
    ..threads['review'] = const [
      ReviewThread(id: 'c1', title: '“line”', comments: [], onPage: false),
    ];
  final body = doc([p('First line.'), p('Last line.')]);
  final (editor, _) = await openPage(tester, body, backend: backend);
  await caret(tester, editor, 0, 3);
  backend.fileGate = Completer();
  return (editor, backend);
}

Future<void> _paste(WidgetTester tester, EditorController editor) =>
    press(tester, LogicalKeyboardKey.keyV, control: true);

final _writes = <String, Future<void> Function(WidgetTester tester, EditorController editor)>{
  'a file goes in': _paste,
  'a block moves': (tester, editor) async => unawaited(editor.pages!.turnIntoPage(editor.idAt(1))),
  'a thread is answered': (tester, editor) async => unawaited(editor.review!.resolve('c1')),
};

// Lets the held write end, which leaves the page as `_written`.
Future<void> _finish(WidgetTester tester, FakeBackend backend) async {
  backend
    ..revs[editorPage] = 'rev-written'
    ..bodies[editorPage] = _written
    ..fileGate!.complete();
  await tester.pump();
  await tester.pump();
}

// Past the pause a save waits for.
Future<void> _pause(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 1));
  await tester.pumpAndSettle();
}

List<String> _lines(EditorController editor) => [
  for (var line = 0; line < editor.lineCount; line++) editor.lineAt(line).text,
];

void main() {
  for (final MapEntry(key: name, value: start) in _writes.entries) {
    testWidgets('letters typed while $name are kept, and merged with it', (tester) async {
      final (editor, backend) = await _open(tester);
      await start(tester, editor);
      await tester.pump();
      await typeInto(tester, _typed, _typed.length);
      await _finish(tester, backend);
      expect(_lines(editor).first, _typed);

      backend.saveMerges.add(_merged);
      await _pause(tester);
      expect(backend.saved.single, contains(_typed));
      expect(backend.savedOver, ['rev-0']);
      expect(_lines(editor), [_typed, 'Written.']);
    });

    testWidgets('the page shows what was written once $name and nothing was typed', (tester) async {
      final (editor, backend) = await _open(tester);
      await start(tester, editor);
      await _finish(tester, backend);
      await _pause(tester);
      if (name != 'a block moves') expect(_lines(editor), ['First line.', 'Written.']);
      expect(backend.saveTries, isEmpty);
    });
  }

  testWidgets('a title typed during a write is kept', (tester) async {
    final (editor, backend) = await _open(tester);
    await _paste(tester, editor);
    shellWorkspace(tester).pages.setProperty(editorPage, 'title', 'Journal 2026');
    await _finish(tester, backend);
    await _pause(tester);
    expect(backend.savedFrontmatter.single, contains('Journal 2026'));
  });

  testWidgets('letters typed and taken back leave what was written shown', (tester) async {
    final (editor, backend) = await _open(tester);
    await _paste(tester, editor);
    await typeInto(tester, _typed, _typed.length);
    await _finish(tester, backend);
    await typeInto(tester, 'First line.', 3);
    backend.saveMerges.add(_written);
    await _pause(tester);
    expect(_lines(editor), ['First line.', 'Written.']);
    expect(await shellWorkspace(tester).pages.saveAll(), isTrue);
  });

  testWidgets('a save asked for during a write waits for it', (tester) async {
    final (editor, backend) = await _open(tester);
    await _paste(tester, editor);
    await typeInto(tester, _typed, _typed.length);
    final saved = shellWorkspace(tester).pages.saveAll();
    await tester.pump();
    expect(backend.saveTries, isEmpty);

    backend.saveMerges.add(_merged);
    await _finish(tester, backend);
    await tester.pumpAndSettle();
    expect(await saved, isTrue);
    expect(_lines(editor), [_typed, 'Written.']);
  });

  testWidgets('letters typed during a write that fails are saved', (tester) async {
    final (editor, backend) = await _open(tester);
    backend.failNext = 'The vault is read-only.';
    await _paste(tester, editor);
    await typeInto(tester, _typed, _typed.length);
    backend.fileGate!.complete();
    await _pause(tester);
    expect(_lines(editor).first, _typed);
    expect(backend.saved.single, contains(_typed));
  });

  for (final typed in [true, false]) {
    testWidgets('a page left during a write ${typed ? 'saves what was typed' : 'closes quietly'}', (
      tester,
    ) async {
      final (editor, backend) = await _open(tester);
      await _paste(tester, editor);
      if (typed) await typeInto(tester, _typed, _typed.length);
      unawaited(shellWorkspace(tester).openPage('Reading list.md', 'Reading list'));
      await tester.pumpAndSettle();
      await _finish(tester, backend);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(backend.saved, typed ? [contains(_typed)] : isEmpty);
    });
  }
}
