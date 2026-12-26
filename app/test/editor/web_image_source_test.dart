// Fetching web images over real local connections: what the request carries, redirects, the
// local network, sizes and kinds.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui';

import 'package:cortexmd/src/editor/web_image_source.dart';
import 'package:cortexmd/src/editor/web_svg.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/icon_files.dart';

final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
);
const _svg =
    '<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20">'
    '<rect width="40" height="20"/><script>alert(1)</script></svg>';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late HttpServer server;
  late List<HttpRequest> requests;
  late void Function(HttpRequest request) answer;

  setUp(() async {
    // The test binding answers every request itself; these are real.
    HttpOverrides.global = null;
    requests = [];
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    server.listen((request) {
      requests.add(request);
      answer(request);
    });
  });

  tearDown(() => server.close(force: true));

  void send(HttpRequest request, List<int> bytes, [String type = 'image/png']) => request.response
    ..headers.contentType = ContentType.parse(type)
    ..add(bytes)
    ..close();

  Uri at(String path, [String host = 'pics.example']) =>
      Uri.parse('http://$host:${server.port}$path');

  // Every name leads to the test's server; `inside` is on the local network.
  HttpImageSource source({int maxBytes = 1 << 20}) => HttpImageSource(
    lookup: (host) async => [
      if (host == 'inside.example') InternetAddress('127.0.0.2') else InternetAddress('127.0.0.1'),
    ],
    mayReach: (address) => address.address != '127.0.0.2',
    maxBytes: maxBytes,
  );

  Matcher fails(WebImageProblem problem) => throwsA(problem);

  test('an image comes with its size, asked for without referrer, cookies or sign-in', () async {
    answer = (request) {
      request.response.cookies.add(Cookie('track', '1'));
      send(request, _png);
    };
    final images = source();
    final picture = await images.load(at('/a.png'));
    await images.load(at('/b.png'));
    expect((picture.size, picture.isSvg), (const Size(1, 1), false));
    expect(requests, hasLength(2));
    for (final request in requests) {
      for (final name in ['referer', 'cookie', 'authorization', 'origin']) {
        expect(request.headers[name], isNull, reason: name);
      }
      expect(request.headers.value('host'), 'pics.example:${server.port}');
    }
  });

  test('an SVG is read as shapes', () async {
    answer = (request) => send(request, utf8.encode(_svg), 'image/svg+xml');
    final picture = await source().load(at('/a.svg'));
    expect((picture.size, picture.isSvg), (const Size(40, 20), true));
    expect(requests, hasLength(1));
  });

  test('an SVG holding a bitmap is refused, and one too long says so', () async {
    final body = '<image href="data:image/png;base64,${base64Encode(_png)}" width="4" height="4"/>';
    final svg = _svg.replaceFirst('<rect', '$body<rect');
    answer = (request) => send(request, utf8.encode(svg), 'image/svg+xml');
    await expectLater(source().load(at('/a.svg')), fails(WebImageProblem.unreadable));
    final long = _svg + ' ' * (maxSvgBytes + 1 - _svg.length);
    answer = (request) => send(request, utf8.encode(long), 'image/svg+xml');
    await expectLater(source().load(at('/a.svg')), fails(WebImageProblem.tooLarge));
  });

  test('an address on the local network is never connected to', () async {
    answer = (request) => send(request, _png);
    await expectLater(source().load(at('/a.png', 'inside.example')), fails(WebImageProblem.local));
    // With the real check, this server itself is out of reach.
    await expectLater(
      HttpImageSource().load(at('/a.png', '127.0.0.1')),
      fails(WebImageProblem.local),
    );
    await expectLater(
      HttpImageSource().load(at('/a.png', 'localhost')),
      fails(WebImageProblem.local),
    );
    expect(requests, isEmpty);
  });

  test('redirects are followed, but not to the local network or another scheme', () async {
    answer = (request) {
      final to = request.uri.queryParameters['to'];
      to == null
          ? send(request, _png)
          : (request.response
              ..statusCode = 302
              ..headers.set('location', to)
              ..close());
    };
    Future<WebPicture> to(String address) =>
        source().load(at('/r?to=${Uri.encodeQueryComponent(address)}'));

    expect((await to('/a.png')).size, const Size(1, 1));
    await expectLater(to('${at('/a.png', 'inside.example')}'), fails(WebImageProblem.local));
    for (final address in [
      'file:///etc/passwd',
      'data:image/png;base64,AA',
      'http://me:pw@pics.example:${server.port}/a.png',
    ]) {
      await expectLater(to(address), fails(WebImageProblem.failed));
    }
    requests.clear();
    answer = (request) => request.response
      ..statusCode = 302
      ..headers.set('location', '/again')
      ..close();
    await expectLater(source().load(at('/again')), fails(WebImageProblem.failed));
    expect(requests, hasLength(6));
  });

  test('a file past the limit is refused, whether or not it says its size', () async {
    answer = (request) => send(request, List.filled(2000, 1));
    await expectLater(source(maxBytes: 1999).load(at('/a')), fails(WebImageProblem.tooLarge));
    answer = (request) {
      request.response
        ..contentLength = 2000
        ..add(List.filled(2000, 1))
        ..close();
    };
    await expectLater(source(maxBytes: 1999).load(at('/a')), fails(WebImageProblem.tooLarge));
  });

  test('an image of too many pixels is refused before it is decoded', () async {
    final huge = _pngSaying([0, 1, 0x86, 0xa0]);
    answer = (request) => send(request, huge);
    await expectLater(source().load(at('/huge.png')), fails(WebImageProblem.tooLarge));
  });

  group('an icon, whatever its name says,', () {
    Future<WebPicture> load(Uint8List icon) {
      answer = (request) => send(request, icon);
      return source(maxBytes: 5 << 20).load(at('/a.png'));
    }

    test('comes with the size of its largest picture', () async {
      final icon = iconFile([iconBitmap(16, 16), _png, iconBitmap(256, 256)]);
      expect((await load(icon)).size, const Size(256, 256));
    });

    test('is taken up to 4096 x 4096 pixels', () async {
      expect((await load(iconFile([iconBitmap(4096, 4096)]))).size, const Size(4096, 4096));
    });

    test('is refused one row above that, as a cursor is', () async {
      final bitmap = iconBitmap(4096, 4097);
      await expectLater(load(iconFile([bitmap])), fails(WebImageProblem.tooLarge));
      await expectLater(load(iconFile([bitmap], cursor: true)), fails(WebImageProblem.tooLarge));
    });

    test('is refused for a huge PNG beside a small picture', () async {
      // 5000 pixels each way, which a PNG by itself may have.
      final png = _pngSaying([0, 0, 0x13, 0x88]);
      expect((await load(png)).size, const Size(5000, 5000));
      await expectLater(load(iconFile([iconBitmap(32, 32), png])), fails(WebImageProblem.tooLarge));
    });
  });

  test('what isn’t an image, an error and a dead address each say why', () async {
    answer = (request) => send(request, utf8.encode('<html></html>'), 'text/html');
    await expectLater(source().load(at('/page')), fails(WebImageProblem.unreadable));
    answer = (request) => request.response
      ..statusCode = 404
      ..close();
    await expectLater(source().load(at('/gone')), fails(WebImageProblem.failed));
    final dead = at('/a.png');
    await server.close(force: true);
    await expectLater(source().load(dead), fails(WebImageProblem.offline));
  });

  test('closing stops a load under way', () async {
    final asked = Completer<void>();
    answer = (_) => asked.complete();
    final images = source();
    final load = images.load(at('/slow.png'));
    unawaited(asked.future.then((_) => images.close()));
    await expectLater(load, throwsA(isA<WebImageProblem>()));
  });

  test('only internet addresses count as public', () {
    for (final address in [
      '0.0.0.0', '10.0.0.1', '100.64.0.1', '127.0.0.1', '169.254.169.254', '172.16.0.1', //
      '172.31.255.255', '192.168.1.1', '224.0.0.1', '255.255.255.255', '::', '::1', //
      '::ffff:192.168.1.1', 'fd00::1', 'fe80::1', 'ff02::1', '2002:c0a8:0101::1', //
      '64:ff9b::c0a8:101',
    ]) {
      expect(isPublicAddress(InternetAddress(address)), isFalse, reason: address);
    }
    for (final address in [
      '8.8.8.8', '100.63.255.255', '100.128.0.0', '172.15.0.1', '172.32.0.1', //
      '2606:4700::1111', '64:ff9b::808:808',
    ]) {
      expect(isPublicAddress(InternetAddress(address)), isTrue, reason: address);
    }
  });
}

// The one-pixel PNG saying it is `side` each way, with its header's checksum.
Uint8List _pngSaying(List<int> side) {
  final png = Uint8List.fromList(_png)..setRange(16, 24, [...side, ...side]);
  return png..setRange(29, 33, _crc(png.sublist(12, 29)));
}

List<int> _crc(List<int> bytes) {
  var crc = 0xffffffff;
  for (final byte in bytes) {
    crc ^= byte;
    for (var bit = 0; bit < 8; bit++) {
      crc = crc.isOdd ? (crc >> 1) ^ 0xedb88320 : crc >> 1;
    }
  }
  crc ^= 0xffffffff;
  return [crc >> 24, crc >> 16 & 0xff, crc >> 8 & 0xff, crc & 0xff];
}
