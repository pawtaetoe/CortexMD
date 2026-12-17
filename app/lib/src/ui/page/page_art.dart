// A page's cover and icon above its title (React's PageCover, PageIcon and IconPicker), kept
// in its frontmatter as React keeps them: `icon` an emoji, `cover` the stored image's
// `<id>.<ext>`. Add icon and Add cover stay quiet until the header is hovered or they have
// the focus; on a phone they always show.
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../../core/backend.dart';
import '../../core/pick_cover.dart';
import '../../editor/note_saver.dart';
import '../../rust/api/app.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../kit/tokens.dart';

// The icons offered first, as React's IconPicker.
const suggestedIcons = [
  '📄', '📝', '📌', '📚', '💡', '🧠', '✅', '🎯', '🚀', '🔬', '🛠️', '📅', //
  '💬', '❤️', '⭐', '🔥', '🌱', '🎨', '🎵', '🏠', '✈️', '💰', '📈', '🔒',
];

// The longest icon kept, in UTF-16 units (React's maxLength).
const _iconLength = 16;

String _scalar(Map<String, Object?>? properties, String key) => switch (properties?[key]) {
  final String text => text.trim(),
  _ => '',
};

class PageArt extends StatefulWidget {
  const PageArt({
    super.key,
    required this.path,
    required this.saver,
    required this.backend,
    required this.editable,
    required this.hovered,
  });

  final String path;
  final NoteSaver saver;
  final Backend backend;
  final bool editable;
  // The pointer is over the page's header, which shows Add icon and Add cover.
  final ValueListenable<bool> hovered;

  @override
  State<PageArt> createState() => _PageArtState();
}

class _PageArtState extends State<PageArt> {
  var _busy = false;
  String? _problem;

  Future<void> _addCover() async {
    final picked = await pickCover();
    if (picked == null || !mounted) return;
    switch (picked) {
      case CoverRefused(:final words):
        setState(() => _problem = words);
      case CoverImage(:final name, :final bytes):
        setState(() {
          _busy = true;
          _problem = null;
        });
        try {
          await widget.saver.exclusive(
            (rev) => widget.backend.setCover(widget.path, rev, name, bytes),
          );
        } on Object catch (error) {
          if (mounted) setState(() => _problem = failureWords(error));
        } finally {
          if (mounted) setState(() => _busy = false);
        }
    }
  }

  void _set(String key, String? value) {
    try {
      widget.saver.setProperty(key, value);
    } on BridgeError catch (error) {
      setState(() => _problem = error.message);
    }
  }

  Future<void> _pickIcon(String icon) async {
    final picked = await showPanel<String>(context, (context) => IconPicker(icon: icon));
    if (picked != null) _set('icon', picked.isEmpty ? null : picked);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueSelector<Map<String, Object?>?, (String, String)>(
      listenable: widget.saver.properties,
      select: (properties) => (_scalar(properties, 'icon'), _scalar(properties, 'cover')),
      builder: (context, art, _) {
        final (icon, cover) = art;
        final editable = widget.editable;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (cover.isNotEmpty)
              PageCover(
                path: widget.path,
                src: cover,
                backend: widget.backend,
                onChange: editable && !_busy ? _addCover : null,
                onRemove: editable ? () => _set('cover', null) : null,
              ),
            if (icon.isNotEmpty)
              Padding(
                padding: EdgeInsets.only(top: cover.isEmpty ? 0 : Space.md),
                child: editable
                    ? Pressable(
                        onPressed: () => _pickIcon(icon),
                        label: 'Change icon',
                        radius: Space.radius,
                        padding: const EdgeInsets.symmetric(horizontal: Space.xs),
                        child: ExcludeSemantics(child: _IconGlyph(icon)),
                      )
                    : Semantics(label: 'Icon', child: _IconGlyph(icon)),
              ),
            if (editable && (icon.isEmpty || cover.isEmpty))
              _Quiet(
                hovered: widget.hovered,
                busy: _busy,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (icon.isEmpty)
                      _QuietButton(
                        icon: Icons.sentiment_satisfied_alt_outlined,
                        label: 'Add icon',
                        onPressed: () => _pickIcon(''),
                      ),
                    if (cover.isEmpty)
                      _QuietButton(
                        icon: Icons.image_outlined,
                        label: _busy ? 'Adding cover…' : 'Add cover',
                        onPressed: _busy ? null : _addCover,
                      ),
                  ],
                ),
              ),
            if (_problem != null)
              Semantics(
                liveRegion: true,
                child: Padding(
                  padding: const EdgeInsets.only(left: Space.sm, top: Space.xxs),
                  child: Text(
                    _problem!,
                    style: TextStyle(fontSize: Font.small, color: palette.error),
                  ),
                ),
              ),
          ],
        );
      },
    );
  }
}

class _IconGlyph extends StatelessWidget {
  const _IconGlyph(this.icon);

  final String icon;

  @override
  Widget build(BuildContext context) =>
      Text(icon, style: const TextStyle(fontSize: 46, height: 1.25));
}

// Shows its child while the header is hovered, it has the focus or it is busy; always on
// a phone, which has no pointer to hover with.
class _Quiet extends StatefulWidget {
  const _Quiet({required this.hovered, required this.busy, required this.child});

  final ValueListenable<bool> hovered;
  final bool busy;
  final Widget child;

  @override
  State<_Quiet> createState() => _QuietState();
}

class _QuietState extends State<_Quiet> {
  var _focused = false;

  @override
  Widget build(BuildContext context) {
    return Focus(
      skipTraversal: true,
      canRequestFocus: false,
      onFocusChange: (focused) => setState(() => _focused = focused),
      child: ValueListenableBuilder<bool>(
        valueListenable: widget.hovered,
        child: widget.child,
        builder: (context, hovered, child) => AnimatedOpacity(
          opacity: hovered || _focused || widget.busy || isPhone(context) ? 1 : 0,
          duration: Motion.colour,
          curve: Motion.curve,
          child: child,
        ),
      ),
    );
  }
}

class _QuietButton extends StatelessWidget {
  const _QuietButton({required this.icon, required this.label, required this.onPressed});

  final IconData icon;
  final String label;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: onPressed,
      padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 3),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 15, color: palette.muted),
          const SizedBox(width: 6),
          Text(
            label,
            style: TextStyle(fontSize: Font.small, color: palette.muted),
          ),
        ],
      ),
    );
  }
}

// The cover across the top of the page: 30% of the window's height, kept between 160 and
// 288 px, with Change cover and Remove cover over its corner.
class PageCover extends StatefulWidget {
  const PageCover({
    super.key,
    required this.path,
    required this.src,
    required this.backend,
    this.onChange,
    this.onRemove,
  });

  final String path;
  final String src;
  final Backend backend;
  final VoidCallback? onChange;
  final VoidCallback? onRemove;

  @override
  State<PageCover> createState() => _PageCoverState();
}

class _PageCoverState extends State<PageCover> {
  late Future<Attachment> _file = widget.backend.attachment(widget.path, widget.src);

  @override
  void didUpdateWidget(PageCover old) {
    super.didUpdateWidget(old);
    if (old.src != widget.src) _file = widget.backend.attachment(widget.path, widget.src);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final height = (MediaQuery.sizeOf(context).height * 0.3).clamp(160.0, 288.0);
    return Semantics(
      image: true,
      label: 'Cover image',
      child: SizedBox(
        height: height,
        child: ClipRRect(
          borderRadius: BorderRadius.circular(Space.radius),
          child: Stack(
            fit: StackFit.expand,
            children: [
              ColoredBox(color: palette.codeFill),
              FutureBuilder<Attachment>(
                future: _file,
                builder: (context, file) => switch (file) {
                  AsyncSnapshot(hasError: true) => _Missing(),
                  AsyncSnapshot(:final data?) => _image(data.path),
                  _ => const SizedBox.shrink(),
                },
              ),
              if (widget.onChange != null || widget.onRemove != null)
                Positioned(
                  right: Space.sm,
                  bottom: Space.sm,
                  child: Container(
                    decoration: BoxDecoration(
                      color: palette.raised.withAlpha(230),
                      borderRadius: BorderRadius.circular(Space.radiusSm),
                      border: Border.all(color: palette.border),
                    ),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        if (widget.onChange != null)
                          _CoverButton(label: 'Change cover', onPressed: widget.onChange!),
                        if (widget.onRemove != null)
                          _CoverButton(label: 'Remove cover', onPressed: widget.onRemove!),
                      ],
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _image(String file) => file.toLowerCase().endsWith('.svg')
      ? SvgPicture.file(File(file), fit: BoxFit.cover)
      : Image.file(
          File(file),
          fit: BoxFit.cover,
          // Shown as it decodes, never a flash of nothing.
          gaplessPlayback: true,
          errorBuilder: (context, _, _) => _Missing(),
        );
}

class _Missing extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Center(
      child: Text(
        'This cover image can’t be found.',
        style: TextStyle(fontSize: Font.small, color: palette.muted),
      ),
    );
  }
}

class _CoverButton extends StatelessWidget {
  const _CoverButton({required this.label, required this.onPressed});

  final String label;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => Pressable(
    onPressed: onPressed,
    padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.xs),
    child: Text(
      label,
      style: TextStyle(fontSize: Font.small, color: Palette.of(context).text),
    ),
  );
}

// Chooses a page's icon: a suggested one, any emoji typed in, or none. Pops with the icon,
// '' to remove it, or nothing when closed.
class IconPicker extends StatefulWidget {
  const IconPicker({super.key, required this.icon});

  final String icon;

  @override
  State<IconPicker> createState() => _IconPickerState();
}

class _IconPickerState extends State<IconPicker> {
  final _typed = TextEditingController();

  @override
  void dispose() {
    _typed.dispose();
    super.dispose();
  }

  void _use() {
    final icon = _typed.text.trim();
    if (icon.isNotEmpty) Navigator.pop(context, icon);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return PanelCard(
      label: 'Choose an icon',
      width: 360,
      child: Padding(
        padding: const EdgeInsets.all(Space.lg),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('Choose an icon', onClose: () => Navigator.pop(context)),
            const SizedBox(height: Space.md),
            Wrap(
              spacing: 2,
              runSpacing: 2,
              children: [
                for (final each in suggestedIcons)
                  Pressable(
                    onPressed: () => Navigator.pop(context, each),
                    label: each,
                    selected: each == widget.icon,
                    padding: const EdgeInsets.all(Space.tight),
                    child: Text(each, style: const TextStyle(fontSize: 22)),
                  ),
              ],
            ),
            const SizedBox(height: Space.md),
            Row(
              children: [
                Expanded(
                  child: TextField(
                    controller: _typed,
                    autofocus: !isPhone(context),
                    maxLength: _iconLength,
                    style: TextStyle(fontSize: Font.ui, color: palette.text),
                    onSubmitted: (_) => _use(),
                    decoration: InputDecoration(
                      isDense: true,
                      counterText: '',
                      labelText: 'Any emoji',
                      labelStyle: TextStyle(fontSize: Font.small, color: palette.muted),
                      border: const OutlineInputBorder(),
                    ),
                  ),
                ),
                const SizedBox(width: Space.sm),
                Pressable(
                  onPressed: _use,
                  fill: palette.hover,
                  padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.sm),
                  child: Text(
                    'Use',
                    style: TextStyle(fontSize: Font.ui, color: palette.text),
                  ),
                ),
              ],
            ),
            if (widget.icon.isNotEmpty) ...[
              const SizedBox(height: Space.sm),
              Align(
                alignment: Alignment.centerLeft,
                child: Pressable(
                  onPressed: () => Navigator.pop(context, ''),
                  child: Text(
                    'Remove icon',
                    style: TextStyle(fontSize: Font.ui, color: palette.error),
                  ),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}
