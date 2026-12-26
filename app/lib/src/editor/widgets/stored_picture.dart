// A picture drawn from a stored file: an SVG by flutter_svg, any other by Flutter. A file
// too costly to draw looks as each place shows one that fails.
import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../../rust/api/app.dart';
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
    return Image.file(
      File(file.path),
      height: height,
      fit: fit,
      alignment: alignment,
      cacheWidth: cacheWidth,
      gaplessPlayback: gaplessPlayback,
      errorBuilder: (context, _, _) => broken(context),
    );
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
