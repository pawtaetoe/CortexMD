// Shares from other apps: what the plugin hands over becomes one share, and the Save to
// CortexMD sheet puts it in a new page or at the end of a chosen one, pictures after.
import 'dart:typed_data';

import 'package:cortexmd/src/core/incoming_shares.dart';
import 'package:cortexmd/src/editor/file_import.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/share_sheet.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:receive_sharing_intent/receive_sharing_intent.dart';

import 'support/shell_harness.dart';

const _link = 'A great read https://example.com/post';

IncomingFile _picture(String name) =>
    (name: name, size: () async => 3, read: () async => Uint8List.fromList([1, 2, 3]));

Future<void> _share(WidgetTester tester, IncomingShare share) async {
  final context = tester.element(find.byType(Shell));
  showShareSheet(context, shellWorkspace(tester), share);
  await tester.pumpAndSettle();
}

Finder _inSheet(String text) =>
    find.descendant(of: find.byType(ShareSheet), matching: find.text(text));

// The sheet's title field, holding `text`.
Finder _titled(String text) => find.descendant(
  of: find.byType(ShareSheet),
  matching: find.byWidgetPredicate(
    (widget) => widget is EditableText && widget.controller.text == text,
  ),
);

// Types `query` in the sheet's page search, and waits out its pause.
Future<void> _find(WidgetTester tester, String query) async {
  final field = find.descendant(of: find.byType(ShareSheet), matching: find.byType(TextField));
  await tester.enterText(field, query);
  await tester.pump(const Duration(milliseconds: 200));
  await tester.pumpAndSettle();
}

void main() {
  test('text, links and pictures shared together make one share', () {
    final share = shareOf([
      SharedMediaFile(path: _link, type: SharedMediaType.text),
      SharedMediaFile(path: '/cache/photo.jpg', type: SharedMediaType.image),
      SharedMediaFile(path: '/cache/clip.mp4', type: SharedMediaType.video),
    ])!;
    expect(share.text, _link);
    expect([for (final image in share.images) image.name], ['photo.jpg']);
    expect(share.title, _link);
    expect(
      shareOf([SharedMediaFile(path: '/cache/clip.mp4', type: SharedMediaType.video)]),
      isNull,
    );
    expect(shareOf([SharedMediaFile(path: '  ', type: SharedMediaType.text)]), isNull);
  });

  // iOS's Share Extension hands over a link as a URL, and copies pictures into the App Group's
  // folder, so they take the same way in as Android's.
  test('a link and a picture from the iOS Share Extension make one share', () {
    const group = '/private/var/mobile/Containers/Shared/AppGroup/0F1E';
    final share = shareOf([
      SharedMediaFile(path: 'https://example.com/post', type: SharedMediaType.url),
      SharedMediaFile(path: '$group/My photo.jpg', type: SharedMediaType.image),
    ])!;
    expect(share.text, 'https://example.com/post');
    expect([for (final image in share.images) image.name], ['My photo.jpg']);
  });

  test('a web address is a share, and a link into CortexMD is not', () {
    SharedMediaFile url(String path) => SharedMediaFile(path: path, type: SharedMediaType.url);
    expect(shareOf([url('https://example.com/a')])?.text, 'https://example.com/a');
    expect(shareOf([url('cortexmd://join?server=https%3A%2F%2Fnotes.example.com')]), isNull);
  });

  test('a new page is titled by the subject, the first line or the picture', () {
    expect(const IncomingShare(text: 'Line one\nLine two').title, 'Line one');
    expect(const IncomingShare(text: 'Body', subject: 'Post').title, 'Post');
    expect(IncomingShare(text: '', images: [_picture('cat.png')]).title, 'cat.png');
    expect(IncomingShare(text: 'x' * 120).title, '${'x' * 80}…');
  });

  testWidgets('a share saves as a new page, which opens', (tester) async {
    final fake = await pumpShell(tester);
    await _share(tester, const IncomingShare(text: _link));
    expect(find.text('Save to CortexMD'), findsOneWidget);
    expect(find.text(_link), findsOneWidget);
    expect(_titled('A great read'), findsOneWidget);

    await tester.enterText(find.widgetWithText(TextField, 'A great read'), 'Reading');
    await tester.tap(find.text('Save as new page'));
    await tester.pumpAndSettle();
    expect(fake.sharedIn, [('Reading.md', _link)]);
    expect(find.text('Save to CortexMD'), findsNothing);
    final current = shellWorkspace(tester).tabs.current.value;
    expect(current, isA<PageTarget>().having((page) => page.path, 'path', 'Reading.md'));
    expect(find.text('Saved to “Reading”.'), findsOneWidget);
  });

  testWidgets('a link-only share is titled by its host', (tester) async {
    await pumpShell(tester);
    await _share(tester, const IncomingShare(text: 'https://example.com/post'));
    expect(_titled('example.com'), findsOneWidget);
  });

  testWidgets('a share goes at the end of a page found by name', (tester) async {
    final fake = await pumpShell(tester);
    await _share(tester, const IncomingShare(text: _link));
    await tester.tap(find.text('Add to a page…'));
    await tester.pumpAndSettle();
    await _find(tester, 'nothing like it');
    expect(find.text('No page is called “nothing like it”.'), findsOneWidget);

    await _find(tester, 'jour');
    await tester.tap(_inSheet('Journal'));
    await tester.pumpAndSettle();
    expect(fake.sharedIn, [('Journal.md', _link)]);
    expect(shellWorkspace(tester).tabs.currentPath.value, 'Journal.md');
  });

  testWidgets('shared pictures go in after the text, each at the page’s new rev', (tester) async {
    final fake = await pumpShell(tester);
    await _share(
      tester,
      IncomingShare(text: '', images: [_picture('cat.png'), _picture('dog.png')]),
    );
    expect(find.text('2 pictures'), findsOneWidget);
    await tester.tap(find.text('Save as new page'));
    await tester.pumpAndSettle();
    expect(fake.sharedIn, [('cat.png.md', '')]);
    expect(
      [for (final import in fake.imports) (import.$2, import.$4)],
      [('rev-shared-1', 'cat.png'), ('rev-0', 'dog.png')],
    );
  });

  testWidgets('a picture that fails leaves the others and the text, said once the page is open', (
    tester,
  ) async {
    final fake = await pumpShell(tester);
    await _share(
      tester,
      IncomingShare(text: _link, images: [_picture('site.png'), _picture('dog.png')]),
    );
    fake.failNext = 'The disk is full. Free some space, then try again.';
    await tester.tap(find.text('Save as new page'));
    await tester.pumpAndSettle();

    expect(fake.sharedIn, [('A great read.md', _link)]);
    expect([for (final import in fake.imports) import.$4], ['dog.png']);
    // The sheet is closed, so nothing is left to press a second time.
    expect(find.byType(ShareSheet), findsNothing);
    expect(shellWorkspace(tester).tabs.currentPath.value, 'A great read.md');
    expect(
      find.text(
        'Saved the text to “A great read”. Couldn’t add site.png: The disk is full. Free some '
        'space, then try again.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('a picture without text that fails is never called saved', (tester) async {
    final fake = await pumpShell(tester);
    await _share(tester, IncomingShare(text: '', images: [_picture('cat.png')]));
    fake.failNext = 'The disk is full.';
    await tester.tap(find.text('Save as new page'));
    await tester.pumpAndSettle();
    expect(find.text('Couldn’t add cat.png to “cat.png”: The disk is full.'), findsOneWidget);
    expect(find.textContaining('Saved'), findsNothing);
  });

  testWidgets('a picture too large refuses the whole share before anything is written', (
    tester,
  ) async {
    final fake = await pumpShell(tester);
    final IncomingFile large = (
      name: 'huge.png',
      size: () async => maxAttachmentBytes + 1,
      read: () async => throw StateError('Read a picture that is too large.'),
    );
    await _share(tester, IncomingShare(text: _link, images: [_picture('cat.png'), large]));
    await tester.tap(find.text('Save as new page'));
    await tester.pumpAndSettle();
    expect(fake.sharedIn, isEmpty);
    expect(fake.imports, isEmpty);
    expect(
      find.text(
        'Couldn’t save what was shared. “huge.png” is larger than 100 MB, the most a file can be.',
      ),
      findsOneWidget,
    );
    expect(find.byType(ShareSheet), findsOneWidget);
  });

  testWidgets('a page search that fails says so with Try again, not that no page exists', (
    tester,
  ) async {
    final fake = await pumpShell(tester);
    await _share(tester, const IncomingShare(text: _link));
    await tester.tap(find.text('Add to a page…'));
    await tester.pumpAndSettle();

    fake.searchFails = true;
    await _find(tester, 'jour');
    expect(find.text('The server is unreachable.'), findsOneWidget);
    expect(_inSheet('Try again'), findsOneWidget);
    expect(find.textContaining('No page is called'), findsNothing);

    fake.searchFails = false;
    await tester.tap(_inSheet('Try again'));
    await tester.pumpAndSettle();
    expect(find.text('The server is unreachable.'), findsNothing);
    expect(_inSheet('Journal'), findsOneWidget);
  });

  testWidgets('no page is named before the search has answered', (tester) async {
    final fake = await pumpShell(tester);
    await _share(tester, const IncomingShare(text: _link));
    await tester.tap(find.text('Add to a page…'));
    await tester.pumpAndSettle();

    final field = find.descendant(of: find.byType(ShareSheet), matching: find.byType(TextField));
    await tester.enterText(field, 'nothing like it');
    await tester.pump();
    expect(find.textContaining('No page is called'), findsNothing);

    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expect(fake.searches, ['nothing like it']);
    expect(find.text('No page is called “nothing like it”.'), findsOneWidget);
  });

  testWidgets('a share that fails keeps the sheet open and says why', (tester) async {
    final fake = await pumpShell(tester);
    await _share(tester, const IncomingShare(text: _link));
    await tester.tap(find.text('Add to a page…'));
    await tester.pumpAndSettle();
    await _find(tester, 'reading');
    fake.pages['local']!.remove('Reading list.md');
    await tester.tap(_inSheet('Reading list'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Couldn’t save what was shared.'), findsOneWidget);
    expect(find.text('Save to CortexMD'), findsOneWidget);
  });
}
