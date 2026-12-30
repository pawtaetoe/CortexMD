// A word an input method is still composing stays when the page changes under it, and the
// change shows, or merges with the word, once the word is in, given up or left.
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

const _start = 'First line.';
const _word = 'First line. にほ';
final _outside = jsonEncode(doc([p('Outside.'), p(_start), p('Last line.')]));
final _merged = jsonEncode(doc([p('Outside.'), p(_word), p('Last line.')]));
const _outsideLines = ['Outside.', _start, 'Last line.'];
const _mergedLines = ['Outside.', _word, 'Last line.'];

Future<(EditorController, FakeBackend)> _open(WidgetTester tester) async {
  final backend = FakeBackend()
    ..reviews[editorPage] = 'review'
    ..threads['review'] = const [
      ReviewThread(id: 'c1', title: '“line”', comments: [], onPage: false),
    ];
  final body = doc([p(_start), p('Last line.')]);
  final (editor, _) = await openPage(tester, body, backend: backend);
  await caret(tester, editor, 0, _start.length);
  return (editor, backend);
}

// Leaves `text` in the focused line, all after its first words still being composed.
Future<void> _compose(WidgetTester tester, String text) async {
  tester.testTextInput.updateEditingValue(
    TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
      composing: TextRange(start: _start.length, end: text.length),
    ),
  );
  await tester.pump();
}

// Another app leaves the page as `body`.
Future<void> _outsideWrite(
  WidgetTester tester,
  FakeBackend backend, {
  String? body,
  String rev = 'rev-outside',
}) async {
  backend
    ..revs[editorPage] = rev
    ..bodies[editorPage] = body ?? _outside
    ..eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([editorPage])));
  await tester.pump();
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

// The text of the line with the focus, composed text included.
String _shown(EditorController editor) => editor.mountedLines
    .map((id) => editor.handleOf(id)!)
    .singleWhere((handle) => handle.focusNode?.hasFocus ?? false)
    .controller!
    .text;

void main() {
  testWidgets('a word composed as another app writes stays, and merges once it is in', (
    tester,
  ) async {
    final (editor, backend) = await _open(tester);
    await _compose(tester, _word);
    await _outsideWrite(tester, backend);
    await _pause(tester);
    expect(_shown(editor), _word);
    expect(editor.composing, isTrue);
    expect(backend.saveTries, isEmpty);

    backend.saveMerges.add(_merged);
    await typeInto(tester, _word, _word.length);
    await _pause(tester);
    expect(backend.saved.single, contains(_word));
    expect(backend.savedOver, ['rev-0']);
    expect(_lines(editor), _mergedLines);
  });

  testWidgets('a composition given up shows what another app wrote', (tester) async {
    final (editor, backend) = await _open(tester);
    await _compose(tester, _word);
    await _outsideWrite(tester, backend);
    expect(_shown(editor), _word);

    await typeInto(tester, _start, _start.length);
    await _pause(tester);
    expect(_lines(editor), _outsideLines);
    expect(backend.saveTries, isEmpty);
  });

  testWidgets('the last of two writes shows once the composition is given up', (tester) async {
    final (editor, backend) = await _open(tester);
    await _compose(tester, _word);
    await _outsideWrite(tester, backend);
    await _outsideWrite(tester, backend, body: jsonEncode(doc([p('Later.')])), rev: 'rev-later');
    expect(_shown(editor), _word);

    await typeInto(tester, _start, _start.length);
    await _pause(tester);
    expect(_lines(editor), ['Later.']);
  });

  testWidgets('a word put in and undone at once still shows what another app wrote', (
    tester,
  ) async {
    final (editor, backend) = await _open(tester);
    await _compose(tester, _word);
    await _outsideWrite(tester, backend);
    await typeInto(tester, _word, _word.length);
    editor.undo();
    await tester.pump();
    expect(_lines(editor), [_start, 'Last line.']);

    backend.saveMerges.add(_outside);
    await _pause(tester);
    expect(_lines(editor), _outsideLines);
    expect(editor.canUndo, isFalse);
  });

  testWidgets('a word composed as another app writes is saved once the focus goes', (tester) async {
    final (editor, backend) = await _open(tester);
    await _compose(tester, _word);
    await _outsideWrite(tester, backend);
    backend.saveMerges.add(_merged);
    FocusManager.instance.primaryFocus!.unfocus();
    await _pause(tester);
    expect(backend.saved.single, contains(_word));
    expect(backend.savedOver, ['rev-0']);
    expect(_lines(editor), _mergedLines);
  });

  for (final written in [true, false]) {
    testWidgets('a word composed as the page closes is saved${written ? ' over a write' : ''}', (
      tester,
    ) async {
      final (_, backend) = await _open(tester);
      await _compose(tester, _word);
      if (written) {
        await _outsideWrite(tester, backend);
        backend.saveMerges.add(_merged);
      }
      unawaited(shellWorkspace(tester).openPage('Reading list.md', 'Reading list'));
      await tester.pumpAndSettle();
      await _pause(tester);
      expect(tester.takeException(), isNull);
      expect(backend.saved.single, contains(_word));
      expect(backend.savedOver, ['rev-0']);

      unawaited(shellWorkspace(tester).openPage(editorPage, 'Journal'));
      await tester.pumpAndSettle();
      expect(find.textContaining(_word, findRichText: true), findsWidgets);
    });
  }

  for (final conflict in [false, true]) {
    testWidgets('a word composed as a save ${conflict ? 'overlaps' : 'merges'} stays', (
      tester,
    ) async {
      final (editor, backend) = await _open(tester);
      const typed = 'First line. に';
      await typeInto(tester, typed, typed.length);
      final gate = backend.saveGate = Completer();
      await _pause(tester);
      await _compose(tester, _word);
      final merged = jsonEncode(doc([p('Outside.'), p(typed), p('Last line.')]));
      if (conflict) {
        backend
          ..revs[editorPage] = 'rev-outside'
          ..bodies[editorPage] = _outside
          ..saveConflicts.add('Journal.conflict-1.md');
      } else {
        backend.saveMerges.add(merged);
      }
      gate.complete();
      await _pause(tester);
      expect(_shown(editor), _word);
      // Held, not saved over and over.
      expect(backend.saveTries, hasLength(1));

      backend.saveMerges.add(_merged);
      await typeInto(tester, _word, _word.length);
      await _pause(tester);
      expect(backend.saveTries, [(editorPage, 'rev-0'), (editorPage, 'rev-0')]);
      expect(backend.saved.last, contains(_word));
      expect(_lines(editor), _mergedLines);
    });
  }

  testWidgets('a composition given up after a merge shows the merge', (tester) async {
    final (editor, backend) = await _open(tester);
    const typed = 'First line. に';
    await typeInto(tester, typed, typed.length);
    final gate = backend.saveGate = Completer();
    await _pause(tester);
    await _compose(tester, _word);
    backend
      ..revs[editorPage] = 'rev-merged'
      ..saveMerges.add(jsonEncode(doc([p('Outside.'), p(typed), p('Last line.')])));
    gate.complete();
    await _pause(tester);
    expect(_shown(editor), _word);

    await typeInto(tester, typed, typed.length);
    await _pause(tester);
    expect(_lines(editor), ['Outside.', typed, 'Last line.']);
    expect(backend.saveTries, hasLength(1));
  });

  testWidgets('a word composed as the page writes for itself stays, and merges', (tester) async {
    final (editor, backend) = await _open(tester);
    final gate = backend.fileGate = Completer();
    unawaited(editor.review!.resolve('c1'));
    await tester.pump();
    await _compose(tester, _word);
    backend
      ..revs[editorPage] = 'rev-written'
      ..bodies[editorPage] = _outside;
    gate.complete();
    await _pause(tester);
    expect(_shown(editor), _word);

    backend.saveMerges.add(_merged);
    await typeInto(tester, _word, _word.length);
    await _pause(tester);
    expect(backend.savedOver, ['rev-0']);
    expect(_lines(editor), _mergedLines);
  });

  testWidgets('a word being composed is saved before the page writes for itself', (tester) async {
    final (editor, backend) = await _open(tester);
    await _compose(tester, _word);
    unawaited(editor.review!.resolve('c1'));
    await tester.pump();
    await _pause(tester);
    expect(backend.saved.single, contains(_word));
  });

  testWidgets('a word being composed over a write is saved as every page is', (tester) async {
    final (editor, backend) = await _open(tester);
    await _compose(tester, _word);
    await _outsideWrite(tester, backend);
    backend.saveMerges.add(_merged);
    expect(await shellWorkspace(tester).pages.saveAll(), isTrue);
    await tester.pumpAndSettle();
    expect(backend.saved.single, contains(_word));
    expect(_lines(editor), _mergedLines);
  });

  testWidgets('a word that could not be saved is not lost to the write held for it', (
    tester,
  ) async {
    final (editor, backend) = await _open(tester);
    await _compose(tester, _word);
    await _outsideWrite(tester, backend);
    backend.saveFails = const BridgeError(code: 'IO', message: 'The disk is full.');
    await typeInto(tester, _word, _word.length);
    await _pause(tester);
    expect(_lines(editor), [_word, 'Last line.']);

    backend
      ..saveFails = null
      ..saveMerges.add(_merged);
    expect(await shellWorkspace(tester).pages.saveAll(), isTrue);
    await tester.pumpAndSettle();
    expect(_lines(editor), _mergedLines);
  });
}
