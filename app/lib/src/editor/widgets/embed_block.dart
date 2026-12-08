// An `![[…]]` embed: an image shows in the page, scaled down to fit and decoded at the
// size shown; any other file (a PDF too, for now) is a card with its name and size. The
// file is looked up once per page and name.
import 'dart:io';

import 'package:flutter/material.dart';

import '../../rust/api/app.dart';
import '../../ui/tokens.dart';
import '../editor_controller.dart';

const _images = {'png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp'};
const _maxHeight = 480.0;

final _found = <(String, String), Future<Attachment>>{};

class EmbedBlock extends StatelessWidget {
  const EmbedBlock({super.key, required this.editor, required this.src, this.name});

  final EditorController editor;
  final String src;
  final String? name;

  bool get _isImage => _images.contains(src.split('.').last.toLowerCase());

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = name ?? src.split('/').last;
    final found = _found.putIfAbsent((
      editor.pagePath,
      src,
    ), () => editor.backend.attachment(editor.pagePath, src));
    return FutureBuilder<Attachment>(
      future: found,
      builder: (context, snapshot) {
        final file = snapshot.data;
        if (snapshot.hasError) {
          return _Card(name: shown, note: 'File not found', palette: palette, missing: true);
        }
        if (file == null) return _Card(name: shown, note: '', palette: palette);
        if (!_isImage) {
          final pdf = src.toLowerCase().endsWith('.pdf');
          return _Card(
            name: shown,
            note: '${pdf ? 'PDF · ' : ''}${_size(file.size.toInt())}',
            palette: palette,
          );
        }
        return LayoutBuilder(
          builder: (context, constraints) {
            final ratio = MediaQuery.devicePixelRatioOf(context);
            final width = constraints.maxWidth;
            final aspect = file.width != null && file.height != null && file.height! > 0
                ? file.width! / file.height!
                : null;
            final height = aspect == null ? null : (width / aspect).clamp(0.0, _maxHeight);
            return Semantics(
              image: true,
              label: shown,
              child: ClipRRect(
                borderRadius: BorderRadius.circular(Space.radius),
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxHeight: _maxHeight),
                  child: Image.file(
                    File(file.path),
                    height: height,
                    fit: BoxFit.contain,
                    alignment: Alignment.centerLeft,
                    cacheWidth: (width * ratio).round(),
                    errorBuilder: (context, _, _) => _Card(
                      name: shown,
                      note: 'This image can’t be shown',
                      palette: palette,
                      missing: true,
                    ),
                  ),
                ),
              ),
            );
          },
        );
      },
    );
  }

  static String _size(int bytes) => switch (bytes) {
    < 1024 => '$bytes B',
    < 1024 * 1024 => '${(bytes / 1024).toStringAsFixed(0)} KB',
    _ => '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB',
  };
}

class _Card extends StatelessWidget {
  const _Card({
    required this.name,
    required this.note,
    required this.palette,
    this.missing = false,
  });

  final String name;
  final String note;
  final Palette palette;
  final bool missing;

  @override
  Widget build(BuildContext context) {
    return Container(
      decoration: BoxDecoration(
        border: Border.all(color: palette.border),
        borderRadius: BorderRadius.circular(Space.radius),
      ),
      padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: 10),
      child: Row(
        children: [
          Icon(missing ? Icons.link_off : Icons.attach_file, size: 16, color: palette.muted),
          const SizedBox(width: Space.sm),
          Expanded(
            child: Text(
              name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: Font.ui, color: palette.text),
            ),
          ),
          if (note.isNotEmpty)
            Text(
              note,
              style: TextStyle(
                fontSize: Font.small,
                color: missing ? palette.error : palette.faint,
              ),
            ),
        ],
      ),
    );
  }
}
