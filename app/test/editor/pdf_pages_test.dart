// A PDF embed's first page: drawn once per width step, kept for the last pages shown, and
// drawn again after a failure.
import 'package:cortexmd/src/editor/widgets/embed_block.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';

void main() {
  setUp(EmbedLookups.vaultOpened);

  testWidgets('a small window resize keeps the page drawn', (tester) async {
    final backend = FakeBackend();
    backend.attachments['paper.pdf'] = Attachment(
      path: '/vault/paper.pdf',
      size: BigInt.from(4096),
    );
    await openPage(tester, {
      'type': 'doc',
      'content': [
        {
          'type': 'fileEmbed',
          'attrs': {'src': 'paper.pdf', 'name': null},
        },
      ],
    }, backend: backend);
    final shown = find.bySemanticsLabel(RegExp('^First page of paper.pdf'));
    final widths = <double>{};
    final reads = <int>[];
    for (final window in [300.0, 310.0, 320.0]) {
      tester.view.physicalSize = Size(window, 900);
      await tester.pumpAndSettle();
      widths.add(tester.getSize(shown).width);
      reads.add(backend.pdfReads.length);
    }

    expect(widths, hasLength(3));
    expect(reads, [2, 2, 2]);
  });

  test('a page that failed to draw is drawn again next time', () async {
    final backend = FakeBackend()..pdfFails = 1;

    await expectLater(EmbedLookups.firstPage(backend, '/vault/paper.pdf', 320), throwsA(anything));
    final page = await EmbedLookups.firstPage(backend, '/vault/paper.pdf', 320);

    expect(page.width, 320);
    expect(backend.pdfReads, hasLength(2));
  });

  test('the least recently shown page is dropped past 24 pages', () async {
    final backend = FakeBackend();
    Future<void> show(int width) => EmbedLookups.firstPage(backend, '/vault/paper.pdf', width);
    for (var width = 1; width <= 24; width++) {
      await show(width);
    }
    await show(1);
    expect(backend.pdfReads, hasLength(24));

    await show(25);
    await show(1);
    expect(backend.pdfReads, hasLength(25));
    await show(2);
    expect(backend.pdfReads, hasLength(26));
  });
}
