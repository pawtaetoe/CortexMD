// Picks an image for a page's cover with the system's file dialog (React's coverImage.js):
// PNG, JPEG, GIF, WebP or SVG, up to 100 MB.
import 'dart:typed_data';

import 'package:file_picker/file_picker.dart';

const coverExtensions = ['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg'];
const maxCoverBytes = 100 * 1024 * 1024;

// A picked image, or why it can't be a cover.
sealed class CoverPick {
  const CoverPick();
}

class CoverImage extends CoverPick {
  const CoverImage(this.name, this.bytes);

  final String name;
  final Uint8List bytes;
}

class CoverRefused extends CoverPick {
  const CoverRefused(this.words);

  final String words;
}

// What the picked file is as a cover; null when nothing was picked.
CoverPick? coverFrom(String name, Uint8List? bytes, int size) {
  final dot = name.lastIndexOf('.');
  final extension = dot < 0 ? '' : name.substring(dot + 1).toLowerCase();
  if (!coverExtensions.contains(extension)) {
    return const CoverRefused('Choose a PNG, JPEG, GIF, WebP or SVG image for the cover.');
  }
  if (size > maxCoverBytes) {
    return const CoverRefused('That image is over 100 MB. Choose a smaller one for the cover.');
  }
  if (bytes == null) return const CoverRefused('That image couldn’t be read. Try another.');
  return CoverImage(name, bytes);
}

Future<CoverPick?> pickCoverImage() async {
  final picked = await FilePicker.platform.pickFiles(
    dialogTitle: 'Choose a cover image',
    type: FileType.custom,
    allowedExtensions: coverExtensions,
    withData: true,
  );
  final file = picked?.files.single;
  if (file == null) return null;
  return coverFrom(file.name, file.bytes, file.size);
}

// The picker Add cover opens; tests give their own.
Future<CoverPick?> Function() pickCover = pickCoverImage;
