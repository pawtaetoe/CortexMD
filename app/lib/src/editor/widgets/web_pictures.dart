// The page's web images: the bar above its text offering Load images, and the pictures
// below the text naming them once they were asked for.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../../ui/kit/buttons.dart';
import '../../ui/kit/tokens.dart';
import '../../ui/page/conflict_notices.dart';
import '../web_image_source.dart';
import '../web_images.dart';

const _maxHeight = 480.0;
// Decoded no larger than this either way, enough for the note's column on a sharp screen.
const _decodedEdge = 2048;
// The space held while a picture loads.
const _loadingSize = Size(224, 112);

// Offers to load the page's web images; nothing on a page without any. Once pressed it keeps
// its height, so the text below doesn't move.
class WebImagesBar extends StatefulWidget {
  const WebImagesBar({super.key, required this.images});

  final WebImages images;

  @override
  State<WebImagesBar> createState() => _WebImagesBarState();
}

class _WebImagesBarState extends State<WebImagesBar> {
  final _button = FocusNode(debugLabel: 'load images');
  final _words = FocusNode(debugLabel: 'web images', skipTraversal: true);
  var _height = 0.0;

  @override
  void dispose() {
    _button.dispose();
    _words.dispose();
    super.dispose();
  }

  void _load() {
    _height = context.size!.height;
    // The button goes; its keyboard user stays here.
    if (_button.hasPrimaryFocus) _words.requestFocus();
    widget.images.load();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.images,
    builder: (context, _) {
      final WebImages(:waiting, :shown, :failed) = widget.images;
      if (waiting + shown == 0) return const SizedBox.shrink();
      final failures = switch (failed) {
        0 => '',
        1 => ' 1 image didn’t load.',
        _ => ' $failed images didn’t load.',
      };
      return ConstrainedBox(
        constraints: BoxConstraints(minHeight: _height),
        child: Focus(
          focusNode: _words,
          child: NoticeBox(
            quiet: true,
            words: '${waiting > 0 ? _waitingWords(waiting, shown > 0) : _shownWords}$failures',
            actions: [
              if (waiting > 0) LabelButton('Load images', focusNode: _button, onPressed: _load),
            ],
          ),
        ),
      );
    },
  );
}

const _shownWords = 'Showing images from other websites until you close this page.';

String _waitingWords(int count, bool more) {
  final images = '$count ${more ? 'more ' : ''}${count == 1 ? 'image' : 'images'}';
  return '$images from other websites. Loading ${count == 1 ? 'it' : 'them'} tells those '
      'websites that someone opened this page.';
}

// The pictures below the text at `spot`; nothing until they were asked for.
class WebPictures extends StatefulWidget {
  const WebPictures({super.key, required this.images, required this.spot});

  final WebImages images;
  final ImageSpot spot;

  @override
  State<WebPictures> createState() => _WebPicturesState();
}

class _WebPicturesState extends State<WebPictures> {
  late List<WebImage> _shown = widget.images.shownAt(widget.spot);

  @override
  void initState() {
    super.initState();
    widget.images.addListener(_changed);
  }

  @override
  void didUpdateWidget(WebPictures old) {
    super.didUpdateWidget(old);
    _shown = widget.images.shownAt(widget.spot);
  }

  @override
  void dispose() {
    widget.images.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    final shown = widget.images.shownAt(widget.spot);
    if (!listEquals(shown, _shown)) setState(() => _shown = shown);
  }

  // A picture above the visible page is about to change size: the page scrolls by the
  // difference, so the reader's place stays put.
  void _keepPlace() {
    final row = context.findRenderObject() as RenderBox?;
    final scrollable = Scrollable.maybeOf(context);
    final page = scrollable?.context.findRenderObject();
    if (row == null || !row.hasSize || page == null) return;
    final before = row.size.height;
    if (row.localToGlobal(Offset(0, before), ancestor: page).dy > 0) return;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !row.attached) return;
      final position = scrollable!.position;
      final to = position.pixels + row.size.height - before;
      if (to != position.pixels) position.jumpTo(to);
    });
  }

  @override
  Widget build(BuildContext context) {
    if (_shown.isEmpty) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.sm),
      child: Wrap(
        spacing: Space.sm,
        runSpacing: Space.sm,
        children: [
          for (final (at, image) in _shown.indexed)
            _Picture(
              key: ValueKey((at, image.address)),
              images: widget.images,
              image: image,
              onResize: _keepPlace,
            ),
        ],
      ),
    );
  }
}

class _Picture extends StatefulWidget {
  const _Picture({super.key, required this.images, required this.image, required this.onResize});

  final WebImages images;
  final WebImage image;
  // Told before a new state shows.
  final VoidCallback onResize;

  @override
  State<_Picture> createState() => _PictureState();
}

class _PictureState extends State<_Picture> {
  late final _state = widget.images.watch(widget.image.address);
  // Holds the keyboard's place from Try again through the load.
  final _focus = FocusNode(debugLabel: 'web image', skipTraversal: true);
  final _retry = FocusNode(debugLabel: 'try again');

  @override
  void initState() {
    super.initState();
    _state.addListener(_changed);
  }

  @override
  void dispose() {
    _state.removeListener(_changed);
    _focus.dispose();
    _retry.dispose();
    super.dispose();
  }

  void _changed() {
    widget.onResize();
    final waited = _focus.hasPrimaryFocus;
    setState(() {});
    if (waited && _state.value is PictureFailed) {
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (mounted) _retry.requestFocus();
      });
    }
  }

  void _tryAgain() {
    if (_retry.hasPrimaryFocus) _focus.requestFocus();
    widget.images.retry(widget.image.address);
  }

  @override
  Widget build(BuildContext context) {
    final label = pictureLabel(widget.image);
    final palette = Palette.of(context);
    return Focus(
      focusNode: _focus,
      child: switch (_state.value) {
        PictureLoading() => _loading(label, palette),
        PictureLoaded(:final picture) => _picture(picture, label, palette),
        PictureFailed(:final problem) => _failed(problem, label, palette),
      },
    );
  }

  Widget _loading(String label, Palette palette) => Container(
    constraints: BoxConstraints.tight(_loadingSize),
    padding: const EdgeInsets.all(Space.md),
    alignment: Alignment.center,
    decoration: BoxDecoration(
      color: palette.codeFill,
      borderRadius: BorderRadius.circular(Space.radius),
    ),
    child: Text(
      'Loading $label…',
      maxLines: 3,
      overflow: TextOverflow.ellipsis,
      textAlign: TextAlign.center,
      style: TextStyle(fontSize: Font.ui, color: palette.muted),
    ),
  );

  Widget _picture(WebPicture picture, String label, Palette palette) {
    Widget broken(BuildContext _, Object _, StackTrace? _) =>
        _failed(WebImageProblem.unreadable, label, palette);
    return Semantics(
      image: true,
      label: label,
      child: ClipRRect(
        borderRadius: BorderRadius.circular(Space.radius),
        child: ConstrainedBox(
          constraints: BoxConstraints(maxWidth: picture.size.width, maxHeight: _maxHeight),
          child: AspectRatio(
            aspectRatio: picture.size.aspectRatio,
            child: picture.isSvg
                ? SvgPicture.memory(picture.bytes, excludeFromSemantics: true, errorBuilder: broken)
                : Image(
                    image: ResizeImage(
                      MemoryImage(picture.bytes),
                      width: _decodedEdge,
                      height: _decodedEdge,
                      policy: ResizeImagePolicy.fit,
                    ),
                    fit: BoxFit.contain,
                    excludeFromSemantics: true,
                    errorBuilder: broken,
                  ),
          ),
        ),
      ),
    );
  }

  Widget _failed(WebImageProblem problem, String label, Palette palette) => Container(
    padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.sm),
    decoration: BoxDecoration(
      border: Border.all(color: palette.border),
      borderRadius: BorderRadius.circular(Space.radius),
    ),
    child: Wrap(
      spacing: Space.md,
      runSpacing: Space.sm,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              label,
              style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w500, color: palette.text),
            ),
            Text(
              problem.words,
              style: TextStyle(fontSize: Font.ui, color: palette.error),
            ),
          ],
        ),
        if (problem.canRetry)
          LabelButton(
            'Try again',
            spoken: 'Try again to load $label',
            focusNode: _retry,
            onPressed: _tryAgain,
          ),
      ],
    ),
  );
}

extension on WebImageProblem {
  String get words => switch (this) {
    WebImageProblem.offline => 'Its website couldn’t be reached. You may be offline.',
    WebImageProblem.local => 'It’s on a local network, so it isn’t loaded.',
    WebImageProblem.tooLarge => 'It’s too large to show here.',
    WebImageProblem.unreadable => 'This kind of image can’t be shown here.',
    WebImageProblem.failed => 'It couldn’t be loaded.',
  };

  bool get canRetry => this == WebImageProblem.offline || this == WebImageProblem.failed;
}
