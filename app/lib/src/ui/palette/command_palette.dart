// The command palette (Ctrl+K, docs/03 §4 item 6): a search box over app-core's search.
// Its backdrop fades in and its panel grows from 0.98 over 120 ms (a fade alone under
// reduced motion); ↑/↓ select, Enter opens, Esc closes.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../rust/api/app.dart';
import '../../state/palette_state.dart';
import '../motion.dart';
import '../selector.dart';
import '../tokens.dart';

const _panelWidth = 576.0;
const _resultExtent = 52.0;
const _shownResults = 8;

class PaletteLayer extends StatelessWidget {
  const PaletteLayer({super.key, required this.palette, required this.onOpen});

  final PaletteState palette;
  final void Function(String path, String title) onOpen;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<bool>(
      valueListenable: palette.open,
      builder: (context, open, _) => _PaletteMotion(
        open: open,
        child: CommandPalette(palette: palette, onOpen: onOpen),
      ),
    );
  }
}

// Keeps the palette up while it fades out, then takes it away.
class _PaletteMotion extends StatefulWidget {
  const _PaletteMotion({required this.open, required this.child});

  final bool open;
  final Widget child;

  @override
  State<_PaletteMotion> createState() => _PaletteMotionState();
}

class _PaletteMotionState extends State<_PaletteMotion> with SingleTickerProviderStateMixin {
  late final _motion = AnimationController(vsync: this, duration: Motion.overlay);
  late final _eased = CurvedAnimation(parent: _motion, curve: Motion.curve);

  @override
  void initState() {
    super.initState();
    if (widget.open) _motion.value = 1;
  }

  @override
  void didUpdateWidget(_PaletteMotion old) {
    super.didUpdateWidget(old);
    if (widget.open == old.open) return;
    widget.open ? _motion.forward() : _motion.reverse();
  }

  @override
  void dispose() {
    _eased.dispose();
    _motion.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final reduced = Motion.reduced(context);
    return AnimatedBuilder(
      animation: _motion,
      child: widget.child,
      builder: (context, child) {
        if (_motion.isDismissed) return const SizedBox.shrink();
        final scale = reduced ? 1.0 : Motion.menuScale + (1 - Motion.menuScale) * _eased.value;
        return IgnorePointer(
          ignoring: !widget.open,
          child: FadeTransition(
            opacity: _eased,
            child: Transform.scale(scale: scale, alignment: Alignment.topCenter, child: child),
          ),
        );
      },
    );
  }
}

class CommandPalette extends StatefulWidget {
  const CommandPalette({super.key, required this.palette, required this.onOpen});

  final PaletteState palette;
  final void Function(String path, String title) onOpen;

  @override
  State<CommandPalette> createState() => _CommandPaletteState();
}

class _CommandPaletteState extends State<CommandPalette> {
  final _query = TextEditingController();
  final _focus = FocusNode();

  PaletteState get _palette => widget.palette;

  @override
  void initState() {
    super.initState();
    _palette.open.addListener(_openChanged);
    _openChanged();
  }

  void _openChanged() {
    if (!_palette.open.value) return;
    _query.clear();
    WidgetsBinding.instance.addPostFrameCallback((_) => _focus.requestFocus());
  }

  @override
  void dispose() {
    _palette.open.removeListener(_openChanged);
    _query.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _choose(SearchHit hit) {
    _palette.hide();
    widget.onOpen(hit.path, hit.title);
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return KeyEventResult.ignored;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown:
        _palette.move(1);
      case LogicalKeyboardKey.arrowUp:
        _palette.move(-1);
      case LogicalKeyboardKey.enter:
        final hit = _palette.chosen;
        if (hit != null) _choose(hit);
      case LogicalKeyboardKey.escape:
        _palette.hide();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final colours = Palette.of(context);
    return Stack(
      children: [
        Positioned.fill(
          child: GestureDetector(
            onTap: _palette.hide,
            child: ColoredBox(color: colours.backdrop),
          ),
        ),
        Align(
          alignment: const Alignment(0, -0.76),
          child: Semantics(
            scopesRoute: true,
            namesRoute: true,
            explicitChildNodes: true,
            label: 'Search pages',
            child: Container(
              width: _panelWidth,
              margin: const EdgeInsets.symmetric(horizontal: Space.lg),
              decoration: BoxDecoration(
                color: colours.raised,
                borderRadius: BorderRadius.circular(Space.radiusLg),
                border: Border.all(color: colours.border),
                boxShadow: const [
                  BoxShadow(color: Color(0x331C1917), blurRadius: 48, offset: Offset(0, 24)),
                ],
              ),
              clipBehavior: Clip.antiAlias,
              child: Material(
                type: MaterialType.transparency,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Focus(
                      onKeyEvent: _key,
                      child: TextField(
                        controller: _query,
                        focusNode: _focus,
                        onChanged: _palette.search,
                        style: TextStyle(fontSize: Font.body, color: colours.text),
                        decoration: InputDecoration(
                          hintText: 'Search pages',
                          hintStyle: TextStyle(color: colours.faint),
                          border: InputBorder.none,
                          contentPadding: const EdgeInsets.symmetric(
                            horizontal: Space.lg,
                            vertical: 14,
                          ),
                        ),
                      ),
                    ),
                    Divider(height: 1, thickness: 1, color: colours.border),
                    _Results(palette: _palette, onChoose: _choose),
                  ],
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class _Results extends StatelessWidget {
  const _Results({required this.palette, required this.onChoose});

  final PaletteState palette;
  final ValueChanged<SearchHit> onChoose;

  @override
  Widget build(BuildContext context) {
    final colours = Palette.of(context);
    final words = TextStyle(fontSize: Font.ui, color: colours.muted);
    return ValueListenableBuilder<PaletteResults>(
      valueListenable: palette.results,
      builder: (context, results, _) {
        final hint = switch (results) {
          PaletteResults(:final failure?) => Text(
            'Search failed. $failure',
            style: words.copyWith(color: colours.error),
          ),
          PaletteResults(query: '') => Text('Type to search your pages.', style: words),
          PaletteResults(hits: []) => Text('No pages match “${results.query}”.', style: words),
          _ => null,
        };
        if (hint != null) {
          return Padding(
            padding: const EdgeInsets.symmetric(horizontal: Space.lg, vertical: 14),
            child: Semantics(liveRegion: true, child: hint),
          );
        }
        final hits = results.hits;
        return ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: _resultExtent * _shownResults + Space.md),
          child: ListView.builder(
            shrinkWrap: true,
            padding: const EdgeInsets.symmetric(vertical: 6),
            itemExtent: _resultExtent,
            itemCount: hits.length,
            itemBuilder: (context, index) => ValueSelector<int, bool>(
              listenable: palette.selected,
              select: (selected) => selected == index,
              builder: (context, selected, _) => ResultRow(
                hit: hits[index],
                selected: selected,
                onTap: () => onChoose(hits[index]),
              ),
            ),
          ),
        );
      },
    );
  }
}

// One found page; public so render-scope tests can count its rebuilds.
class ResultRow extends StatelessWidget {
  const ResultRow({super.key, required this.hit, required this.selected, required this.onTap});

  final SearchHit hit;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final colours = Palette.of(context);
    final snippet = hit.snippet.replaceAll(RegExp(r'\s+'), ' ').trim();
    return Semantics(
      button: true,
      selected: selected,
      child: GestureDetector(
        onTap: onTap,
        child: Container(
          margin: const EdgeInsets.symmetric(horizontal: 6),
          padding: const EdgeInsets.symmetric(horizontal: 10),
          decoration: BoxDecoration(
            color: selected ? colours.codeFill : null,
            borderRadius: BorderRadius.circular(Space.radius),
          ),
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                hit.title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: Font.ui,
                  fontWeight: FontWeight.w500,
                  color: colours.text,
                ),
              ),
              if (snippet.isNotEmpty)
                Text(
                  snippet,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: Font.small, color: colours.muted),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
