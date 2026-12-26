// A picture drawn from a stored file: an SVG by flutter_svg, any other by Flutter. A file
// too costly to draw looks as each place shows one that fails.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../../rust/api/app.dart';
import '../icon_limit.dart';
import '../svg_dashes.dart';

// Above the 200 megapixels of phone photos.
const _maxPixels = 250e6;

class StoredPicture extends StatelessWidget {
  const StoredPicture({
    super.key,
    required this.file,
    required this.svg,
    required this.fit,
    required this.broken,
    this.svgBroken,
    this.alignment = Alignment.center,
    this.height,
    this.cacheWidth,
    this.gaplessPlayback = false,
    this.excludeSvgFromSemantics = false,
    this.svgPlaceholder,
  });

  final Attachment file;
  final bool svg;
  final BoxFit fit;
  // Shown for a bitmap that fails or is too large.
  final WidgetBuilder broken;
  // Shown for an SVG that fails or is too heavy; without it the placeholder stays.
  final WidgetBuilder? svgBroken;
  final Alignment alignment;
  final double? height;
  final int? cacheWidth;
  final bool gaplessPlayback;
  final bool excludeSvgFromSemantics;
  final WidgetBuilder? svgPlaceholder;

  @override
  Widget build(BuildContext context) {
    if (svg) {
      final failed = svgBroken;
      return SvgPicture(
        _StoredSvgLoader(File(file.path)),
        height: height,
        fit: fit,
        alignment: alignment,
        excludeFromSemantics: excludeSvgFromSemantics,
        placeholderBuilder: svgPlaceholder,
        errorBuilder: failed == null ? null : (context, _, _) => failed(context),
      );
    }
    if ((file.width ?? 0) * (file.height ?? 0) > _maxPixels) return broken(context);
    return Image(
      image: ResizeImage.resizeIfNeeded(cacheWidth, null, _StoredImage(File(file.path))),
      height: height,
      fit: fit,
      alignment: alignment,
      gaplessPlayback: gaplessPlayback,
      errorBuilder: (context, _, _) => broken(context),
    );
  }
}

// Refuses an icon too large to scale, before any pixel is decoded.
class _StoredImage extends FileImage {
  const _StoredImage(super.file);

  @override
  ImageStreamCompleter loadImage(FileImage key, ImageDecoderCallback decode) =>
      super.loadImage(key, (buffer, {getTargetSize}) async {
        final head = await key.file.openRead(0, 4).expand((bytes) => bytes).toList();
        if (isIcon(head)) await _checkIconSize(buffer);
        return decode(buffer, getTargetSize: getTargetSize);
      });

  Future<void> _checkIconSize(ui.ImmutableBuffer buffer) async {
    // The size of the largest picture inside, not the one the icon's list gives.
    final icon = await ui.ImageDescriptor.encoded(buffer);
    final pixels = icon.width * icon.height;
    icon.dispose();
    if (pixels <= maxIconPixels) return;
    buffer.dispose();
    throw const FormatException('Icon too large to draw.');
  }
}

// Checks the file in the isolate that reads it, before it is drawn.
class _StoredSvgLoader extends SvgFileLoader {
  const _StoredSvgLoader(super.file);

  @override
  String provideSvg(void message) {
    final svg = super.provideSvg(message);
    if (hasTooManyDashes(svg)) throw const FormatException('Too many dashes to draw.');
    return svg;
  }
}
