// What other apps share into CortexMD through the phone's share sheet (docs/03 §5): text
// or a link, and pictures, which the OS has copied to the app's cache. The share that
// started the app comes first, then each one while it runs.
import 'dart:io';

import 'package:receive_sharing_intent/receive_sharing_intent.dart';

import '../editor/file_import.dart';
import 'os_links.dart';

class IncomingShare {
  const IncomingShare({required this.text, this.subject, this.images = const []});

  final String text;
  // The shared page's title, where the other app sends one.
  final String? subject;
  final List<IncomingFile> images;

  // A title for a new page: the subject, else the text's first line, else the first
  // picture's name.
  String get title {
    final line = (subject ?? text).trim().split('\n').first.trim();
    if (line.isNotEmpty) return line.length > 80 ? '${line.substring(0, 80).trimRight()}…' : line;
    return images.isEmpty ? 'Shared' : (images.first.name ?? 'Shared picture');
  }
}

// One share from what the plugin hands over; null when it holds nothing CortexMD takes.
// Links into CortexMD are opened (os_links.dart), not saved.
IncomingShare? shareOf(List<SharedMediaFile> files) {
  final text = [
    for (final file in files)
      if (file.type == SharedMediaType.text ||
          file.type == SharedMediaType.url && !file.path.startsWith(linkScheme))
        file.path.trim(),
  ].where((part) => part.isNotEmpty).join('\n\n');
  final images = [
    for (final file in files)
      if (file.type == SharedMediaType.image) _fileAt(file.path),
  ];
  if (text.isEmpty && images.isEmpty) return null;
  final subject = files.map((file) => file.message?.trim()).nonNulls.where((m) => m.isNotEmpty);
  return IncomingShare(text: text, subject: subject.firstOrNull, images: images);
}

IncomingFile _fileAt(String path) {
  final file = File(path.startsWith('file://') ? Uri.parse(path).toFilePath() : path);
  return (name: file.uri.pathSegments.last, size: file.length, read: file.readAsBytes);
}

// The share that opened the app, then each one after; only phones have a share sheet.
Stream<IncomingShare> incomingShares() async* {
  if (!Platform.isAndroid && !Platform.isIOS) return;
  final plugin = ReceiveSharingIntent.instance;
  final first = shareOf(await plugin.getInitialMedia());
  await plugin.reset();
  if (first != null) yield first;
  await for (final files in plugin.getMediaStream()) {
    final share = shareOf(files);
    if (share != null) yield share;
  }
}
