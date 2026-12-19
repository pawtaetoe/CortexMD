// An `![[…]]` embed: an image shows in the page, scaled down to fit and decoded at the
// size shown. An SVG is drawn by flutter_svg; an AVIF the platform can't decode stays a
// card. A PDF shows its first page, drawn natively by hayro in Rust, over its name and
// size; any other file is a card with its name and size. Each file is looked up once per
// page and name, and a missing one again once the vault's files change.
import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../../rust/api/app.dart';
import '../../rust/api/files.dart';
import '../../ui/kit/motion.dart';
import '../../ui/kit/tokens.dart';
import '../editor_backend.dart';
import '../editor_controller.dart';
import '../image_files.dart';

const _maxHeight = 480.0;
// A PDF's first page shows this wide at most, and this tall before it is drawn (A4).
const _pdfWidth = 360.0;
const _pdfAspect = 1 / 1.414;
// A PDF page is drawn a whole number of these pixels wide, for a small resize to keep it.
const _pdfStep = 160;
// PDF pages kept drawn; the least recently shown goes first.
const _pdfKept = 24;

// Files embeds name, kept for the session, and the PDF pages drawn last.
abstract final class EmbedLookups {
  static final _found = <(String, String), Future<Attachment>>{};
  static final _missing = <(String, String)>{};
  static final _pages = <(String, int), Future<PdfPage>>{};
  // Bumped when missing files are looked up again, for their embeds to.
  static final retried = ValueNotifier(0);

  static Future<Attachment> find(EditorBackend backend, String page, String src) {
    final key = (page, src);
    return _found.putIfAbsent(key, () {
      final found = backend.attachment(page, src);
      found.then<void>(
        (_) {},
        onError: (Object _) {
          _missing.add(key);
        },
      );
      return found;
    });
  }

  // A page that fails to draw is dropped, for the next look to draw it again.
  static Future<PdfPage> firstPage(EditorBackend backend, String file, int width) {
    final key = (file, width);
    final kept = _pages.remove(key);
    if (kept != null) return _pages[key] = kept;
    final drawn = backend.pdfFirstPage(file, width);
    _pages[key] = drawn;
    if (_pages.length > _pdfKept) _pages.remove(_pages.keys.first);
    drawn.then<void>(
      (_) {},
      onError: (Object _) {
        if (identical(_pages[key], drawn)) _pages.remove(key);
      },
    );
    return drawn;
  }

  // Another vault opened: what was found was found in the last one.
  static void vaultOpened() {
    _found.clear();
    _missing.clear();
    _pages.clear();
  }

  // The vault's files changed: embeds whose file was missing look again.
  static void vaultChanged() {
    if (_missing.isEmpty) return;
    _missing.forEach(_found.remove);
    _missing.clear();
    retried.value++;
  }
}

class EmbedBlock extends StatelessWidget {
  const EmbedBlock({super.key, required this.editor, required this.src, this.name});

  final EditorController editor;
  final String src;
  final String? name;

  String get _type => src.split('.').last.toLowerCase();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = name ?? src.split('/').last;
    return ValueListenableBuilder<int>(
      valueListenable: EmbedLookups.retried,
      builder: (context, _, _) => FutureBuilder<Attachment>(
        future: EmbedLookups.find(editor.backend, editor.pagePath, src),
        builder: (context, snapshot) {
          final file = snapshot.data;
          if (snapshot.hasError) {
            return _Card(name: shown, note: 'File not found', palette: palette, missing: true);
          }
          if (file == null) return _Card(name: shown, note: '', palette: palette);
          if (_type == 'pdf') {
            return _PdfPreview(backend: editor.backend, file: file, name: shown);
          }
          final card = _Card(name: shown, note: _size(file.size.toInt()), palette: palette);
          if (!isImageFile(src)) return card;
          return _image(file, shown, palette, card);
        },
      ),
    );
  }

  Widget _image(Attachment file, String shown, Palette palette, Widget card) => LayoutBuilder(
    builder: (context, constraints) {
      final ratio = MediaQuery.devicePixelRatioOf(context);
      final width = constraints.maxWidth;
      final aspect = file.width != null && file.height != null && file.height! > 0
          ? file.width! / file.height!
          : null;
      final height = aspect == null ? null : (width / aspect).clamp(0.0, _maxHeight);
      Widget broken(BuildContext context, Object _, StackTrace? _) => _type == 'avif'
          ? card
          : _Card(name: shown, note: 'This image can’t be shown', palette: palette, missing: true);
      return Semantics(
        image: true,
        label: shown,
        child: ClipRRect(
          borderRadius: BorderRadius.circular(Space.radius),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: _maxHeight),
            child: isSvgFile(src)
                ? SvgPicture.file(
                    File(file.path),
                    height: height,
                    fit: BoxFit.contain,
                    alignment: Alignment.centerLeft,
                    excludeFromSemantics: true,
                    placeholderBuilder: (context) => SizedBox(width: width, height: height),
                    errorBuilder: broken,
                  )
                : Image.file(
                    File(file.path),
                    height: height,
                    fit: BoxFit.contain,
                    alignment: Alignment.centerLeft,
                    cacheWidth: (width * ratio).round(),
                    errorBuilder: broken,
                  ),
          ),
        ),
      );
    },
  );
}

String _size(int bytes) => switch (bytes) {
  < 1024 => '$bytes B',
  < 1024 * 1024 => '${(bytes / 1024).toStringAsFixed(0)} KB',
  _ => '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB',
};

// A PDF's first page as a sheet of paper over its name and size; the sheet keeps an A4
// shape while it is drawn, and a page that can't be drawn leaves the card alone.
class _PdfPreview extends StatelessWidget {
  const _PdfPreview({required this.backend, required this.file, required this.name});

  final EditorBackend backend;
  final Attachment file;
  final String name;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final card = _Card(name: name, note: 'PDF · ${_size(file.size.toInt())}', palette: palette);
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth.clamp(0.0, _pdfWidth);
        final ratio = MediaQuery.devicePixelRatioOf(context);
        final pixels = math.min(
          _pdfStep * (width * ratio / _pdfStep).ceil(),
          (_pdfWidth * ratio).ceil(),
        );
        return FutureBuilder<PdfPage>(
          future: EmbedLookups.firstPage(backend, file.path, pixels),
          builder: (context, snapshot) {
            if (snapshot.hasError) return card;
            final page = snapshot.data;
            final aspect = page == null || page.height == 0 ? _pdfAspect : page.width / page.height;
            return Semantics(
              image: true,
              label: 'First page of $name',
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Container(
                    width: width,
                    height: width / aspect,
                    clipBehavior: Clip.antiAlias,
                    decoration: BoxDecoration(
                      color: palette.codeFill,
                      borderRadius: BorderRadius.circular(Space.radiusSm),
                      border: Border.all(color: palette.border),
                    ),
                    child: AnimatedOpacity(
                      opacity: page == null ? 0 : 1,
                      duration: Motion.reduced(context) ? Duration.zero : Motion.view,
                      child: page == null || page.png.isEmpty
                          ? null
                          : Image.memory(page.png, fit: BoxFit.fill, gaplessPlayback: true),
                    ),
                  ),
                  const SizedBox(height: Space.sm),
                  SizedBox(width: width, child: card),
                ],
              ),
            );
          },
        );
      },
    );
  }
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
      padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.snug),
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
