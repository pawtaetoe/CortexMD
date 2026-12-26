// Fetches an image from a website for the editor, once the reader has asked for it. The
// request carries no referrer, cookies or sign-in, and can't reach this computer or its
// network: every name is looked up here, redirects included, and the connection goes to the
// address that was checked.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter_svg/flutter_svg.dart';

import 'icon_limit.dart';
import 'web_svg.dart';

// Why a web image isn't shown.
enum WebImageProblem implements Exception { offline, local, tooLarge, unreadable, failed }

@immutable
class WebPicture {
  const WebPicture({required this.bytes, required this.size, this.isSvg = false});

  // The file as sent, checked to be an image.
  final Uint8List bytes;
  final ui.Size size;
  final bool isSvg;
}

abstract interface class WebImageSource {
  // The image at `address`; throws a WebImageProblem.
  Future<WebPicture> load(Uri address);

  // Stops every load under way.
  void close();
}

// A decoded image takes four bytes a pixel, whatever its file size.
const _maxPixels = 50 * 1000 * 1000;
const _maxRedirects = 5;
const _timeout = Duration(seconds: 30);
const _connectTimeout = Duration(seconds: 10);

class HttpImageSource implements WebImageSource {
  HttpImageSource({
    this._lookup = InternetAddress.lookup,
    this._mayReach = isPublicAddress,
    this._maxBytes = 20 * 1024 * 1024,
  });

  final Future<List<InternetAddress>> Function(String host) _lookup;
  final bool Function(InternetAddress address) _mayReach;
  final int _maxBytes;
  final _clients = <HttpClient>{};
  var _closed = false;

  @override
  Future<WebPicture> load(Uri address) async {
    final client = HttpClient()
      ..userAgent = 'CortexMD'
      // A proxy would look names up itself, out of reach of the check.
      ..findProxy = null
      ..connectionFactory = (uri, _, _) async =>
          ConnectionTask.fromSocket(Future.value(await _connect(uri)), () {});
    _clients.add(client);
    try {
      final (bytes, isSvg) = await _fetch(client, address).timeout(_timeout);
      return isSvg ? await _svg(bytes) : await _bitmap(bytes);
    } on WebImageProblem {
      rethrow;
    } on SocketException {
      throw WebImageProblem.offline;
    } on Object {
      // A client closed between redirects throws an Error.
      throw WebImageProblem.failed;
    } finally {
      _clients.remove(client);
      client.close(force: true);
    }
  }

  @override
  void close() {
    _closed = true;
    for (final client in [..._clients]) {
      client.close(force: true);
    }
  }

  Future<Socket> _connect(Uri uri) async {
    final addresses = await _lookup(uri.host);
    if (!addresses.every(_mayReach)) throw WebImageProblem.local;
    late SocketException unreached;
    for (final address in addresses) {
      try {
        final socket = await Socket.connect(address, uri.port, timeout: _connectTimeout);
        // The page closed meanwhile: nothing more is sent.
        if (_closed) {
          socket.destroy();
          throw WebImageProblem.failed;
        }
        return uri.isScheme('https') ? await SecureSocket.secure(socket, host: uri.host) : socket;
      } on SocketException catch (error) {
        unreached = error;
      }
    }
    throw unreached;
  }

  Future<(Uint8List, bool)> _fetch(HttpClient client, Uri address) async {
    var at = address;
    for (var redirects = 0; redirects <= _maxRedirects; redirects++) {
      final request = await client.getUrl(at);
      request
        ..followRedirects = false
        ..headers.set(
          HttpHeaders.acceptHeader,
          'image/webp,image/png,image/jpeg,image/gif,image/svg+xml,image/*;q=0.5',
        );
      final response = await request.close();
      if (response.isRedirect) {
        final to = response.headers.value(HttpHeaders.locationHeader);
        await response.drain<void>();
        final next = to == null ? null : at.resolve(to);
        final isWeb = next != null && (next.isScheme('http') || next.isScheme('https'));
        if (!isWeb || next.host.isEmpty || next.userInfo.isNotEmpty) throw WebImageProblem.failed;
        at = next;
        continue;
      }
      if (response.statusCode != HttpStatus.ok) throw WebImageProblem.failed;
      final bytes = await _read(response);
      return (bytes, response.headers.contentType?.subType == 'svg+xml' || _startsAsSvg(bytes));
    }
    throw WebImageProblem.failed;
  }

  Future<Uint8List> _read(HttpClientResponse response) async {
    if (response.contentLength > _maxBytes) throw WebImageProblem.tooLarge;
    final bytes = BytesBuilder(copy: false);
    await for (final chunk in response) {
      bytes.add(chunk);
      if (bytes.length > _maxBytes) throw WebImageProblem.tooLarge;
    }
    return bytes.takeBytes();
  }
}

bool _startsAsSvg(Uint8List bytes) {
  final start = utf8.decode(bytes.take(256).toList(), allowMalformed: true).trimLeft();
  return start.startsWith('<svg') || start.startsWith('<?xml');
}

Future<WebPicture> _bitmap(Uint8List bytes) async {
  ui.ImmutableBuffer? buffer;
  ui.ImageDescriptor? image;
  try {
    buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
    // Reads the size alone, before any pixel is decoded.
    image = await ui.ImageDescriptor.encoded(buffer);
    final maxPixels = isIcon(bytes) ? maxIconPixels : _maxPixels;
    if (image.width * image.height > maxPixels) throw WebImageProblem.tooLarge;
    return WebPicture(bytes: bytes, size: ui.Size(image.width * 1.0, image.height * 1.0));
  } on WebImageProblem {
    rethrow;
  } on Object {
    throw WebImageProblem.unreadable;
  } finally {
    image?.dispose();
    buffer?.dispose();
  }
}

// flutter_svg runs no scripts and loads nothing from an address.
Future<WebPicture> _svg(Uint8List bytes) async {
  if (bytes.length > maxSvgBytes) throw WebImageProblem.tooLarge;
  if (!isLightSvg(bytes)) throw WebImageProblem.unreadable;
  try {
    final drawn = await vg.loadPicture(SvgBytesLoader(bytes), null);
    final size = drawn.size;
    drawn.picture.dispose();
    if (size.isEmpty || !size.isFinite) throw WebImageProblem.unreadable;
    return WebPicture(bytes: bytes, size: size, isSvg: true);
  } on Object {
    throw WebImageProblem.unreadable;
  }
}

// Whether `address` is on the internet, not this computer or its network.
@visibleForTesting
bool isPublicAddress(InternetAddress address) {
  final raw = address.rawAddress;
  if (raw.length == 4) return _isPublicV4(raw);
  if (raw.length != 16) return false;
  // 64:ff9b::/96, an IPv4 address as networks with IPv6 alone name it.
  const translated = [0, 0x64, 0xff, 0x9b, 0, 0, 0, 0, 0, 0, 0, 0];
  if (listEquals(raw.sublist(0, 12), translated)) return _isPublicV4(raw.sublist(12));
  // Public addresses are 2000::/3; 2002::/16 may wrap a private IPv4 address.
  return raw[0] >> 5 == 1 && !(raw[0] == 0x20 && raw[1] == 0x02);
}

bool _isPublicV4(List<int> raw) {
  final [first, second, ...] = raw;
  return switch (first) {
    0 || 10 || 127 => false,
    100 => second < 64 || second > 127,
    169 => second != 254,
    172 => second < 16 || second > 31,
    192 => second != 168,
    _ => first < 224,
  };
}
