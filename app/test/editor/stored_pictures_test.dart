// Pictures drawn from stored files: in a page, as its cover and on a gallery card.
// Each keeps its own fit, decode width and failure look, and a file too costly to
// draw shows that failure look instead.
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/editor/widgets/embed_block.dart';
import 'package:cortexmd/src/ui/page/page_art.dart';
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/icon_files.dart';
import '../support/shell_harness.dart';

const _plain =
    '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60">'
    '<rect width="120" height="60" fill="#3a6"/></svg>';
// One line of 800,000 dashes: enough to refuse, small enough to draw in a test.
const _dashed =
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="100" height="100">'
    '<path d="M0 5H400000" stroke="#000" stroke-width="1" fill="none" stroke-dasharray="0.5"/></svg>';
const _notSvg = '<svg';

const _noCover = 'This cover image can’t be found.';
const _noImage = 'This image can’t be shown';
const _excerpt = 'Build the Flutter shell first.';

Attachment _file(String path, {double width = 100, double height = 50}) =>
    Attachment(path: path, size: BigInt.from(2048), width: width, height: height);

Attachment _svg(String text) {
  final dir = Directory.systemTemp.createTempSync('stored-picture');
  addTearDown(() => dir.deleteSync(recursive: true));
  final file = File('${dir.path}/art.svg')..writeAsStringSync(text);
  return _file(file.path);
}

// Bitmaps by their header's size alone; the file is never there to decode.
Attachment _png({double width = 100, double height = 50}) =>
    _file('/vault/art.png', width: width, height: height);

Future<void> _settle(WidgetTester tester) async {
  await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 300)));
  await tester.pumpAndSettle();
}

Future<void> _embed(WidgetTester tester, String src, Attachment file) async {
  final body = {
    'type': 'doc',
    'content': [
      {
        'type': 'fileEmbed',
        'attrs': {'src': src, 'name': null},
      },
    ],
  };
  await openPage(tester, body, backend: FakeBackend()..attachments[src] = file);
  await _settle(tester);
}

Future<void> _cover(WidgetTester tester, String src, Attachment file) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Material(
        child: PageCover(
          path: 'Journal.md',
          src: src,
          backend: FakeBackend()..attachments[src] = file,
        ),
      ),
    ),
  );
  await _settle(tester);
}

Future<void> _gallery(WidgetTester tester, String src, Attachment file) async {
  final backend = FakeBackend()
    ..attachments[src] = file
    ..previews['Projects/Native app.md'] = (src, _excerpt);
  await pumpShell(tester, backend: backend);
  await tester.tap(find.text('Projects'));
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Show as gallery'));
  await _settle(tester);
}

// What flutter_svg puts inside an SvgPicture once it has drawn the file.
final _drawnSvg = find.descendant(of: find.byType(SvgPicture), matching: find.byType(FittedBox));

SvgPicture _svgPicture(WidgetTester tester) => tester.widget(find.byType(SvgPicture));

Image _image(WidgetTester tester) => tester.widget(find.byType(Image));

Attachment _icon(Uint8List bytes) {
  final dir = Directory.systemTemp.createTempSync('stored-picture');
  addTearDown(() => dir.deleteSync(recursive: true));
  final file = File('${dir.path}/art.bmp')..writeAsBytesSync(bytes);
  // The vault gives no size for an icon.
  return Attachment(path: file.path, size: BigInt.from(bytes.length));
}

Future<Uint8List> _pngFile(WidgetTester tester, int side) async {
  final png = await tester.runAsync(() async {
    final recorder = ui.PictureRecorder();
    Canvas(recorder).drawColor(Colors.green, BlendMode.src);
    final image = await recorder.endRecording().toImage(side, side);
    return image.toByteData(format: ui.ImageByteFormat.png);
  });
  return png!.buffer.asUint8List();
}

// The decoded size of the bitmap shown, or null once it is refused.
Future<Size?> _drawnSize(WidgetTester tester) async {
  final drawn = find.byWidgetPredicate((widget) => widget is RawImage && widget.image != null);
  final refused = find.text(_noCover);
  // Reading the file takes a few turns between real and test time.
  for (var turn = 0; turn < 50; turn++) {
    if (drawn.evaluate().isNotEmpty || refused.evaluate().isNotEmpty) break;
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 100)));
    await tester.pump();
  }
  if (drawn.evaluate().isEmpty) return null;
  final image = tester.widget<RawImage>(drawn).image!;
  return Size(image.width * 1.0, image.height * 1.0);
}

void main() {
  setUp(EmbedLookups.vaultOpened);

  group('each place keeps its own look', () {
    testWidgets('a bitmap in a page fits inside, at the left, decoded at its width', (
      tester,
    ) async {
      await _embed(tester, 'art.png', _png());
      final image = _image(tester);
      final width = tester.getSize(find.byType(Image)).width;
      expect(image.fit, BoxFit.contain);
      expect(image.alignment, Alignment.centerLeft);
      expect(image.height, (width / 2).clamp(0, 480));
      expect((image.image as ResizeImage).width, (width * tester.view.devicePixelRatio).round());
      expect(image.gaplessPlayback, isFalse);
    });

    testWidgets('an SVG in a page fits inside, at the left', (tester) async {
      await _embed(tester, 'art.svg', _svg(_plain));
      final picture = _svgPicture(tester);
      expect(picture.fit, BoxFit.contain);
      expect(picture.alignment, Alignment.centerLeft);
      expect(picture.height, isNotNull);
      expect(picture.excludeFromSemantics, isTrue);
      expect(_drawnSvg, findsOneWidget);
    });

    testWidgets('a bitmap cover fills, decoded whole, without a flash', (tester) async {
      await _cover(tester, 'art.png', _png());
      final image = _image(tester);
      expect(image.fit, BoxFit.cover);
      expect(image.alignment, Alignment.center);
      expect(image.image, isA<FileImage>());
      expect(image.gaplessPlayback, isTrue);
    });

    testWidgets('an SVG cover fills', (tester) async {
      await _cover(tester, 'art.svg', _svg(_plain));
      final picture = _svgPicture(tester);
      expect(picture.fit, BoxFit.cover);
      expect(picture.height, isNull);
      expect(picture.excludeFromSemantics, isFalse);
      expect(_drawnSvg, findsOneWidget);
    });

    testWidgets('a bitmap card fills, decoded at card width', (tester) async {
      await _gallery(tester, 'art.png', _png());
      final image = _image(tester);
      expect(image.fit, BoxFit.cover);
      expect((image.image as ResizeImage).width, isNotNull);
      expect(image.gaplessPlayback, isFalse);
    });

    testWidgets('an SVG card fills', (tester) async {
      await _gallery(tester, 'art.svg', _svg(_plain));
      expect(_svgPicture(tester).fit, BoxFit.cover);
      expect(_drawnSvg, findsOneWidget);
    });

    testWidgets('a broken SVG in a page says so', (tester) async {
      await _embed(tester, 'art.svg', _svg(_notSvg));
      expect(find.text(_noImage), findsOneWidget);
    });

    testWidgets('a broken SVG cover stays blank', (tester) async {
      await _cover(tester, 'art.svg', _svg(_notSvg));
      expect(_drawnSvg, findsNothing);
      expect(find.text(_noCover), findsNothing);
    });

    testWidgets('a broken SVG card shows the page text', (tester) async {
      await _gallery(tester, 'art.svg', _svg(_notSvg));
      expect(find.text(_excerpt), findsOneWidget);
    });
  });

  group('an SVG with too many dashes', () {
    testWidgets('says it cannot be shown in a page', (tester) async {
      await _embed(tester, 'art.svg', _svg(_dashed));
      expect(_drawnSvg, findsNothing);
      expect(find.text('art.svg'), findsOneWidget);
      expect(find.text(_noImage), findsOneWidget);
    });

    testWidgets('is not drawn as a cover', (tester) async {
      await _cover(tester, 'art.svg', _svg(_dashed));
      expect(_drawnSvg, findsNothing);
    });

    testWidgets('leaves a card with the page text', (tester) async {
      await _gallery(tester, 'art.svg', _svg(_dashed));
      expect(_drawnSvg, findsNothing);
      expect(find.text(_excerpt), findsOneWidget);
    });
  });

  group('a bitmap too large to decode', () {
    final huge = _png(width: 30000, height: 30000);

    testWidgets('says it cannot be shown in a page', (tester) async {
      await _embed(tester, 'art.png', huge);
      expect(find.byType(Image), findsNothing);
      expect(find.text(_noImage), findsOneWidget);
    });

    testWidgets('shows the missing cover note', (tester) async {
      await _cover(tester, 'art.png', huge);
      expect(find.byType(Image), findsNothing);
      expect(find.text(_noCover), findsOneWidget);
    });

    testWidgets('leaves a card with the page text', (tester) async {
      await _gallery(tester, 'art.png', huge);
      expect(find.byType(Image), findsNothing);
      expect(find.text(_excerpt), findsOneWidget);
    });

    testWidgets('a picture of 250 million pixels is still decoded', (tester) async {
      await _cover(tester, 'art.png', _png(width: 20000, height: 12500));
      expect(find.byType(Image), findsOneWidget);
    });

    testWidgets('one row of pixels more is not', (tester) async {
      await _cover(tester, 'art.png', _png(width: 20000, height: 12501));
      expect(find.byType(Image), findsNothing);
    });
  });

  // As a cover, which is decoded whole: a page or card scales it down through the same widget.
  group('an icon named as a bitmap', () {
    testWidgets('is drawn from its largest picture', (tester) async {
      final png = await _pngFile(tester, 256);
      final icon = _icon(iconFile([iconBitmap(16, 16), iconBitmap(48, 48), png]));
      await _cover(tester, 'art.bmp', icon);
      expect(await _drawnSize(tester), const Size(256, 256));
    });

    testWidgets('is drawn scaled down in a page', (tester) async {
      await _embed(tester, 'art.bmp', _icon(iconFile([iconBitmap(4096, 4096)])));
      final width = (_image(tester).image as ResizeImage).width!;
      expect(width, lessThan(4096));
      expect(await _drawnSize(tester), Size.square(width * 1.0));
    });

    testWidgets('is refused above 4096 x 4096 pixels', (tester) async {
      await _cover(tester, 'art.bmp', _icon(iconFile([iconBitmap(4096, 4097)])));
      expect(await _drawnSize(tester), isNull);
      expect(find.text(_noCover), findsOneWidget);
    });

    testWidgets('is refused for a large picture after a small one', (tester) async {
      final icon = _icon(iconFile([iconBitmap(16, 16), iconBitmap(4096, 4097)]));
      await _cover(tester, 'art.bmp', icon);
      expect(await _drawnSize(tester), isNull);
      expect(find.text(_noCover), findsOneWidget);
    });
  });
}
