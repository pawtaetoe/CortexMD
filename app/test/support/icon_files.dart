// Icon (ICO) and cursor files for tests.
import 'dart:typed_data';

const _headBytes = 6;
const _entryBytes = 16;

// An icon of `pictures`, each a PNG file or an `iconBitmap`. Its list calls every one 16 x 16.
Uint8List iconFile(List<Uint8List> pictures, {bool cursor = false}) {
  final head = ByteData(_headBytes + _entryBytes * pictures.length)
    ..setUint16(2, cursor ? 2 : 1, Endian.little)
    ..setUint16(4, pictures.length, Endian.little);
  var at = head.lengthInBytes;
  for (final (index, picture) in pictures.indexed) {
    final entry = _headBytes + _entryBytes * index;
    head
      ..setUint8(entry, 16)
      ..setUint8(entry + 1, 16)
      ..setUint32(entry + 8, picture.length, Endian.little)
      ..setUint32(entry + 12, at, Endian.little);
    at += picture.length;
  }
  return Uint8List.fromList([
    ...head.buffer.asUint8List(),
    for (final picture in pictures) ...picture,
  ]);
}

// A whole black bitmap of one bit a pixel, as icons hold it: no file header, and a mask below.
Uint8List iconBitmap(int width, int height) {
  const headerAndColours = 40 + 8;
  final row = (width + 31) ~/ 32 * 4;
  final data = ByteData(headerAndColours + row * height * 2)
    ..setUint32(0, 40, Endian.little)
    ..setInt32(4, width, Endian.little)
    // The mask counts towards the height.
    ..setInt32(8, height * 2, Endian.little)
    ..setUint16(12, 1, Endian.little)
    ..setUint16(14, 1, Endian.little);
  return data.buffer.asUint8List();
}
