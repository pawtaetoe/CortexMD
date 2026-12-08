// The shared-element title (docs/03 §4, Shared Elements): a page's title flies from the
// sidebar row or palette result clicked to its place atop the opened page, by transform
// only, so the eye follows what was clicked. None under reduced motion.
import 'package:flutter/material.dart';

import 'motion.dart';

const _flight = Duration(milliseconds: 220);
// A click this long before the page shows no longer morphs (the read took a while).
const _stale = Duration(seconds: 2);

class _Launch {
  _Launch(this.path, this.rect, this.fontSize) : at = DateTime.now();

  final String path;
  final Rect rect;
  final double fontSize;
  final DateTime at;
}

// Where titles fly from: the title texts showing a page's path, latest mounted last.
class TitleMorph {
  final _sources = <String, List<_MorphSourceState>>{};
  _Launch? _pending;

  // Marks the page at `path` as opened from its title showing now, if one is.
  void launchFrom(String path) {
    final source = _sources[path]?.lastOrNull;
    final box = source?.context.findRenderObject() as RenderBox?;
    if (source == null || box == null || !box.hasSize || !box.attached) {
      _pending = null;
      return;
    }
    final rect = box.localToGlobal(Offset.zero) & box.size;
    _pending = _Launch(path, rect, source.widget.fontSize);
  }

  _Launch? _take(String path) {
    final pending = _pending;
    if (pending == null || pending.path != path) return null;
    _pending = null;
    return DateTime.now().difference(pending.at) < _stale ? pending : null;
  }
}

final titleMorph = TitleMorph();

// A title a page opens from.
class MorphSource extends StatefulWidget {
  const MorphSource({super.key, required this.path, required this.fontSize, required this.child});

  final String path;
  final double fontSize;
  final Widget child;

  @override
  State<MorphSource> createState() => _MorphSourceState();
}

class _MorphSourceState extends State<MorphSource> {
  @override
  void initState() {
    super.initState();
    titleMorph._sources.putIfAbsent(widget.path, () => []).add(this);
  }

  @override
  void didUpdateWidget(MorphSource old) {
    super.didUpdateWidget(old);
    if (old.path == widget.path) return;
    _forget(old.path);
    titleMorph._sources.putIfAbsent(widget.path, () => []).add(this);
  }

  void _forget(String path) {
    final list = titleMorph._sources[path];
    list?.remove(this);
    if (list != null && list.isEmpty) titleMorph._sources.remove(path);
  }

  @override
  void dispose() {
    _forget(widget.path);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

// The page's title, which a launched title flies into; hidden until it lands.
class MorphTarget extends StatefulWidget {
  const MorphTarget({
    super.key,
    required this.path,
    required this.text,
    required this.style,
    required this.child,
  });

  final String path;
  final String text;
  final TextStyle style;
  final Widget child;

  @override
  State<MorphTarget> createState() => _MorphTargetState();
}

class _MorphTargetState extends State<MorphTarget> with SingleTickerProviderStateMixin {
  late final _flightTime = AnimationController(vsync: this, duration: _flight);
  late final _eased = CurvedAnimation(parent: _flightTime, curve: Curves.easeOutCubic);
  OverlayEntry? _entry;
  var _flying = false;

  @override
  void initState() {
    super.initState();
    final launch = titleMorph._take(widget.path);
    if (launch == null) return;
    _flying = true;
    WidgetsBinding.instance.addPostFrameCallback((_) => _fly(launch));
  }

  void _fly(_Launch launch) {
    final box = context.findRenderObject() as RenderBox?;
    final overlay = Overlay.maybeOf(context);
    if (!mounted || box == null || overlay == null || Motion.reduced(context)) return _land();
    final target = box.localToGlobal(Offset.zero);
    final scale = launch.fontSize / (widget.style.fontSize ?? launch.fontSize);
    final style = widget.style;
    _entry = OverlayEntry(
      builder: (context) => AnimatedBuilder(
        animation: _eased,
        builder: (context, child) {
          final t = _eased.value;
          final at = Offset.lerp(launch.rect.topLeft, target, t)!;
          return Positioned(
            left: at.dx,
            top: at.dy,
            child: IgnorePointer(
              child: Transform.scale(
                scale: scale + (1 - scale) * t,
                alignment: Alignment.topLeft,
                child: child,
              ),
            ),
          );
        },
        // An overlay entry has no Material above it: without one, the text takes the debug
        // style (yellow underlines) as it flies.
        child: Material(
          type: MaterialType.transparency,
          child: Text(widget.text, maxLines: 1, softWrap: false, style: style),
        ),
      ),
    );
    overlay.insert(_entry!);
    _flightTime.forward().whenComplete(_land);
  }

  void _land() {
    _entry?.remove();
    _entry = null;
    if (mounted && _flying) setState(() => _flying = false);
  }

  @override
  void dispose() {
    _entry?.remove();
    _eased.dispose();
    _flightTime.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Opacity(opacity: _flying ? 0 : 1, child: widget.child);
}
