// Files pasted while others are still going in wait their turn instead of being lost.
import 'dart:async';

import 'package:cortexmd/src/editor/file_import.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';

final _body = {
  'type': 'doc',
  'content': [
    {
      'type': 'paragraph',
      'content': [
        {'type': 'text', 'text': 'First line.'},
      ],
    },
  ],
};

// Opens the page with imports held at the gate and the caret in its first line.
Future<FakeBackend> _openHeld(WidgetTester tester) async {
  FakeClipboard(tester);
  final backend = FakeBackend()..fileGate = Completer<void>();
  final (editor, _) = await openPage(tester, _body, backend: backend);
  await caret(tester, editor, 0, 3);
  return backend;
}

// Pastes a clipboard image of `size` bytes.
Future<void> _paste(WidgetTester tester, FakeBackend backend, int size) async {
  backend.clipboardPng = Uint8List(size);
  await press(tester, LogicalKeyboardKey.keyV, control: true);
  await tester.pump();
}

List<int> _sizes(FakeBackend backend) => [for (final import in backend.imports) import.$5];

void main() {
  testWidgets('a file pasted while another imports still goes in', (tester) async {
    final backend = await _openHeld(tester);

    await _paste(tester, backend, 3);
    expect(find.text('Adding the pasted image…'), findsOneWidget);
    await _paste(tester, backend, 2);

    backend.fileGate!.complete();
    await tester.pumpAndSettle();
    expect(_sizes(backend), [3, 2]);
    expect(find.text('Adding the pasted image…'), findsNothing);
    expect(find.textContaining('Couldn’t add'), findsNothing);
  });

  testWidgets('a waiting file goes in after the one before it fails, which still says why', (
    tester,
  ) async {
    final backend = await _openHeld(tester);
    backend.failNext = 'The vault is read-only.';

    await _paste(tester, backend, 3);
    await _paste(tester, backend, 2);

    backend.fileGate!.complete();
    await tester.pumpAndSettle();
    expect(_sizes(backend), [2]);
    expect(find.text('Couldn’t add the pasted image. The vault is read-only.'), findsOneWidget);
  });

  testWidgets('as many lots as may wait all go in without a notice', (tester) async {
    final backend = await _openHeld(tester);

    for (var size = 1; size <= maxWaitingBatches + 1; size++) {
      await _paste(tester, backend, size);
    }

    backend.fileGate!.complete();
    await tester.pumpAndSettle();
    expect(_sizes(backend), [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(find.textContaining('weren’t added'), findsNothing);
  });

  testWidgets('a lot past the waiting limit is turned away with a notice', (tester) async {
    final backend = await _openHeld(tester);

    for (var size = 1; size <= maxWaitingBatches + 2; size++) {
      await _paste(tester, backend, size);
    }

    backend.fileGate!.complete();
    await tester.pumpAndSettle();
    expect(_sizes(backend), [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(
      find.text('Some files weren’t added because too many were waiting. Add them again.'),
      findsOneWidget,
    );
  });
}
