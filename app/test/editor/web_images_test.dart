// Web images in a page: nothing is asked of their websites before Load images, the choice
// goes when another page opens, the page itself never changes, and the loading, failed and
// loaded states with their words, focus and place.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:cortexmd/src/editor/model/document.dart';
import 'package:cortexmd/src/editor/web_image_source.dart';
import 'package:cortexmd/src/editor/web_images.dart';
import 'package:cortexmd/src/editor/widgets/web_pictures.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/tiptap.dart';

const cat = 'https://pics.example/cat.png';
const dog = 'https://pics.example/dog.png';

final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
);

WebPicture picture(double width, double height) =>
    WebPicture(bytes: _png, size: Size(width, height));

Map<String, Object?> image(String source) => node('paragraph', [
  text(source, ['plainLink']),
]);

final trip = doc([
  p('Before'),
  image('![A cat]($cat)'),
  node('paragraph', [
    text('See '),
    text('![][dog]', ['plainLink']),
  ]),
  image(
    '![Bad](javascript:alert(1)) ![Data](data:image/png;base64,AA) ![File](file:///etc/passwd)',
  ),
  image('[dog]: $dog'),
]);

Finder inPictures(Finder matching) =>
    find.descendant(of: find.byType(WebPictures), matching: matching);

Future<void> pressLoad(WidgetTester tester) async {
  await tester.tap(find.text('Load images'));
  await tester.pump();
  await tester.pump();
}

void main() {
  final fixture = File('../src/editor/__tests__/webImages.json').readAsStringSync();
  final notes = (jsonDecode(fixture) as Map)['notes'] as List;
  for (final note in notes.cast<Map<String, Object?>>()) {
    test('reads ${note['name']}', () {
      final sources = (note['sources']! as List).cast<String>();
      expect([
        for (final images in webImagesIn(sources))
          [
            for (final image in images) [image.alt, image.address],
          ],
      ], note['images']);
    });
  }

  testWidgets('asks nothing before Load images, then loads the page’s web images', (tester) async {
    final backend = FakeBackend()..webPictures.addAll({cat: picture(300, 200), dog: picture(9, 9)});
    final (editor, _) = await openPage(tester, trip, backend: backend);

    expect(find.textContaining('2 images from other websites.'), findsOneWidget);
    expect(backend.webSources, 0);
    expect(backend.webRequests, isEmpty);
    expect(find.byType(Image), findsNothing);

    final before = editor.toJsonString();
    await pressLoad(tester);
    expect(backend.webRequests, [cat, dog]);
    expect(find.text('Load images'), findsNothing);
    expect(find.textContaining('Showing images from other websites'), findsOneWidget);
    expect(inPictures(find.bySemanticsLabel('A cat')), findsOneWidget);
    expect(inPictures(find.bySemanticsLabel('Image from pics.example')), findsOneWidget);
    expect(tester.getSize(inPictures(find.byType(Image)).first), const Size(300, 200));

    // Read, never edited: nothing to save or undo.
    await tester.pump(const Duration(minutes: 1));
    expect(editor.toJsonString(), before);
    expect(editor.version, 0);
    expect(editor.canUndo, isFalse);
    expect(backend.saved, isEmpty);
  });

  testWidgets('the choice is forgotten when another page opens, and on coming back', (
    tester,
  ) async {
    final backend = FakeBackend()
      ..webPictures[cat] = picture(300, 200)
      ..bodies['Reading list.md'] = jsonEncode(doc([image('![A cat]($cat)')]));
    await openPage(tester, doc([image('![A cat]($cat)')]), backend: backend);
    await pressLoad(tester);
    expect(backend.webRequests, [cat]);

    await tester.tap(find.text('Reading list').first);
    await tester.pumpAndSettle();
    expect(find.text('Load images'), findsOneWidget);
    expect(inPictures(find.byType(Image)), findsNothing);

    await tester.tap(find.text('Journal').first);
    await tester.pumpAndSettle();
    expect(find.text('Load images'), findsOneWidget);
    expect(inPictures(find.byType(Image)), findsNothing);
    expect(backend.webRequests, [cat]);
  });

  testWidgets('a read-only page has it too', (tester) async {
    final backend = FakeBackend()
      ..webPictures[cat] = picture(300, 200)
      ..rights['Journal.md'] = const PageRights(access: EditAccess.read, startsThreads: false);
    await openPage(tester, doc([image('![A cat]($cat)')]), backend: backend);
    expect(backend.webRequests, isEmpty);
    await pressLoad(tester);
    expect(inPictures(find.byType(Image)), findsOneWidget);
  });

  testWidgets('an image added later waits for another press', (tester) async {
    final backend = FakeBackend()..webPictures.addAll({cat: picture(30, 20), dog: picture(9, 9)});
    final (editor, _) = await openPage(
      tester,
      doc([image('![A cat]($cat)'), p('')]),
      backend: backend,
    );
    await pressLoad(tester);

    editor.replaceDocument(
      EditorDocument.fromJson(doc([image('![A cat]($cat)'), image('![Dog]($dog)')])),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('1 more image from other websites.'), findsOneWidget);
    expect(backend.webRequests, [cat]);

    await pressLoad(tester);
    expect(backend.webRequests, [cat, dog]);
  });

  testWidgets('shows pictures in a table cell and none for code', (tester) async {
    final cell = node('tableCell', [image('![A cat]($cat)')]);
    final backend = FakeBackend()..webPictures[cat] = picture(30, 20);
    await openPage(
      tester,
      doc([
        node('table', [
          node('tableRow', [
            node('tableHeader', [p('A')]),
          ]),
          node('tableRow', [cell]),
        ]),
        node('codeBlock', [text('![b]($dog)')], {'language': null}),
      ]),
      backend: backend,
    );
    await pressLoad(tester);
    expect(backend.webRequests, [cat]);
    expect(inPictures(find.byType(Image)), findsOneWidget);
  });

  testWidgets('says it is loading, and why it failed, with Try again by keyboard', (tester) async {
    final slow = Completer<WebPicture>();
    final backend = FakeBackend()..webPictures[cat] = slow;
    await openPage(tester, doc([image('![A cat]($cat)')]), backend: backend);
    final words = find.textContaining('other websites');

    // Tab reaches Load images, and Enter presses it.
    final button = find.ancestor(of: find.text('Load images'), matching: find.byType(Focus)).first;
    Focus.of(tester.element(find.text('Load images'))).requestFocus();
    await tester.pump();
    expect(button, findsOneWidget);
    final top = tester.getTopLeft(find.byType(WebPictures));
    await press(tester, LogicalKeyboardKey.enter);
    await tester.pump();
    expect(find.text('Loading A cat…'), findsOneWidget);
    expect(Focus.of(tester.element(words)).hasPrimaryFocus, isTrue);
    // The bar keeps its height, so the text stays where it was.
    expect(tester.getTopLeft(find.byType(WebPictures)), top);

    slow.completeError(WebImageProblem.offline);
    await tester.pumpAndSettle();
    expect(find.textContaining('You may be offline.'), findsOneWidget);
    expect(find.textContaining('1 image didn’t load.'), findsOneWidget);
    expect(find.bySemanticsLabel('Try again to load A cat'), findsOneWidget);

    backend.webPictures[cat] = WebImageProblem.failed;
    Focus.of(tester.element(find.text('Try again'))).requestFocus();
    await tester.pump();
    await press(tester, LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(find.text('It couldn’t be loaded.'), findsOneWidget);
    expect(Focus.of(tester.element(find.text('Try again'))).hasPrimaryFocus, isTrue);

    backend.webPictures[cat] = picture(30, 20);
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(inPictures(find.byType(Image)), findsOneWidget);
    expect(find.textContaining('didn’t load'), findsNothing);
    expect(backend.webRequests, [cat, cat, cat]);
  });

  testWidgets('one on a local network or too large says so, with nothing to try', (tester) async {
    final backend = FakeBackend()
      ..webPictures.addAll({cat: WebImageProblem.local, dog: WebImageProblem.tooLarge});
    await openPage(tester, trip, backend: backend);
    await pressLoad(tester);
    expect(find.textContaining('on a local network'), findsOneWidget);
    expect(find.textContaining('too large'), findsOneWidget);
    expect(find.text('Try again'), findsNothing);
  });

  testWidgets('a picture above that grows keeps the reader’s place', (tester) async {
    final slow = Completer<WebPicture>();
    final backend = FakeBackend()..webPictures[cat] = slow;
    await openPage(
      tester,
      doc([image('![A cat]($cat)'), for (var at = 1; at <= 40; at++) p('Line $at')]),
      backend: backend,
    );
    await pressLoad(tester);
    final scroll = tester.state<ScrollableState>(
      find.ancestor(of: find.byType(WebPictures).first, matching: find.byType(Scrollable)).first,
    );
    // Just past the picture, whose row is still built.
    final bottom = tester.getBottomLeft(find.byType(WebPictures).first).dy;
    scroll.position.jumpTo(bottom - tester.getTopLeft(find.byWidget(scroll.widget)).dy + 40);
    await tester.pump();
    final line = find.text('Line 8');
    final before = tester.getTopLeft(line).dy;

    slow.complete(picture(400, 400));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(line).dy, moreOrLessEquals(before, epsilon: 0.5));
  });

  testWidgets('a page without web images has no bar', (tester) async {
    await openPage(tester, doc([p('Text'), image('[a](obsidian://b)')]));
    expect(find.text('Load images'), findsNothing);
  });
}
