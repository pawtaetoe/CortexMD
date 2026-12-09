// The command palette (Ctrl+K, ⌘K on macOS, docs/03 §4 item 6): recent pages and commands, and a search
// box over app-core's search. Its backdrop fades in and its panel grows from 0.98 over
// 120 ms (a fade alone under reduced motion); ↑/↓ or the pointer select, Enter opens or runs
// (before a search answers, the top result once it does), Esc closes. Results sit under
// Recent, Pages and Commands headings.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../state/palette_state.dart';
import '../../state/tabs_state.dart';
import '../keys.dart';
import '../motion.dart';
import '../selector.dart';
import '../title_morph.dart';
import '../tokens.dart';

const _panelWidth = 576.0;
const _resultExtent = 52.0;
const _headingExtent = 28.0;
const _shownResults = 8;

class PaletteLayer extends StatelessWidget {
  const PaletteLayer({
    super.key,
    required this.palette,
    required this.onOpen,
    this.fullScreen = false,
  });

  final PaletteState palette;
  final PageOpener onOpen;
  // A phone's Search: the whole screen above the bottom bar, with no backdrop.
  final bool fullScreen;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<bool>(
      valueListenable: palette.open,
      builder: (context, open, _) => _PaletteMotion(
        open: open,
        grow: !fullScreen,
        child: CommandPalette(palette: palette, onOpen: onOpen, fullScreen: fullScreen),
      ),
    );
  }
}

// Keeps the palette up while it fades out, then takes it away.
class _PaletteMotion extends StatefulWidget {
  const _PaletteMotion({required this.open, required this.grow, required this.child});

  final bool open;
  // Whether it grows from 0.98 as it fades in.
  final bool grow;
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
    final reduced = Motion.reduced(context) || !widget.grow;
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
  const CommandPalette({
    super.key,
    required this.palette,
    required this.onOpen,
    this.fullScreen = false,
  });

  final PaletteState palette;
  final PageOpener onOpen;
  final bool fullScreen;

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

  // Opens a page where the click asked, or runs a command.
  void _choose(PaletteItem item, [OpenIn where = OpenIn.here]) {
    switch (item) {
      case PageItem(:final path, :final title):
        // The title morphs from the result, which stays up while the palette fades.
        widget.onOpen(path, title, where);
        _palette.hide();
      case CommandItem(:final command):
        _palette.hide();
        command.run();
    }
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return KeyEventResult.ignored;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown:
        _palette.move(1);
      case LogicalKeyboardKey.arrowUp:
        _palette.move(-1);
      case LogicalKeyboardKey.enter:
        _palette.choose(_choose);
      case LogicalKeyboardKey.escape:
        _palette.hide();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  Widget _field(Palette colours, {Widget? leading}) => Focus(
    onKeyEvent: _key,
    child: TextField(
      controller: _query,
      focusNode: _focus,
      onChanged: _palette.search,
      textInputAction: TextInputAction.search,
      style: TextStyle(fontSize: Font.body, color: colours.text),
      decoration: InputDecoration(
        hintText: 'Search pages and commands',
        hintStyle: TextStyle(color: colours.faint),
        border: InputBorder.none,
        prefixIcon: leading,
        contentPadding: const EdgeInsets.symmetric(horizontal: Space.lg, vertical: 14),
      ),
    ),
  );

  // A phone's Search: the field under a back button, the results filling the rest.
  Widget _screen(Palette colours) => Semantics(
    scopesRoute: true,
    namesRoute: true,
    explicitChildNodes: true,
    label: 'Search',
    child: Material(
      color: colours.page,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _field(
            colours,
            leading: IconButton(
              tooltip: 'Back',
              onPressed: _palette.hide,
              icon: Icon(Icons.arrow_back, color: colours.muted),
            ),
          ),
          Divider(height: 1, thickness: 1, color: colours.border),
          Expanded(
            child: _Results(palette: _palette, onChoose: _choose, fill: true),
          ),
        ],
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final colours = Palette.of(context);
    if (widget.fullScreen) return _screen(colours);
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
            label: 'Command palette',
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
                    _field(colours),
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
  const _Results({required this.palette, required this.onChoose, this.fill = false});

  final PaletteState palette;
  final void Function(PaletteItem item, [OpenIn where]) onChoose;
  // Whether the list takes all the height it is given, as a phone's Search does.
  final bool fill;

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
          PaletteResults(query: '') => null,
          PaletteResults(foundPages: false) => Text(
            'No pages match “${results.query}”.',
            style: words,
          ),
          _ => null,
        };
        final items = results.items;
        // Each group's heading, then its items' indexes.
        final rows = <Object>[];
        for (final (index, item) in items.indexed) {
          final group = _groupOf(item);
          if (index == 0 || _groupOf(items[index - 1]) != group) rows.add(group);
          rows.add(index);
        }
        final list = ListView.builder(
          shrinkWrap: !fill,
          padding: const EdgeInsets.symmetric(vertical: 6),
          itemExtentBuilder: (row, _) =>
              row >= rows.length ? null : (rows[row] is String ? _headingExtent : _resultExtent),
          itemCount: rows.length,
          // A drag through a phone's results puts its keyboard away.
          keyboardDismissBehavior: fill
              ? ScrollViewKeyboardDismissBehavior.onDrag
              : ScrollViewKeyboardDismissBehavior.manual,
          itemBuilder: (context, row) => switch (rows[row]) {
            final String group => _Heading(group),
            final int index => ValueSelector<int, bool>(
              listenable: palette.selected,
              select: (selected) => selected == index,
              builder: (context, selected, _) => ResultRow(
                item: items[index],
                selected: selected,
                onTap: () => onChoose(items[index], clickIntent()),
                onMiddleClick: () => onChoose(items[index], clickIntent(middle: true)),
                onHover: () => palette.selected.value = index,
              ),
            ),
            _ => const SizedBox.shrink(),
          },
        );
        return Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (hint != null)
              Padding(
                padding: const EdgeInsets.fromLTRB(Space.lg, 14, Space.lg, 6),
                child: Semantics(liveRegion: true, child: hint),
              ),
            if (items.isNotEmpty)
              fill
                  ? Expanded(child: list)
                  : ConstrainedBox(
                      constraints: const BoxConstraints(
                        maxHeight: _resultExtent * _shownResults + _headingExtent * 2 + Space.md,
                      ),
                      child: list,
                    ),
          ],
        );
      },
    );
  }
}

String _groupOf(PaletteItem item) => switch (item) {
  PageItem(recent: true) => 'Recent',
  PageItem() => 'Pages',
  CommandItem() => 'Commands',
};

// A group's name over its results, read out as a heading.
class _Heading extends StatelessWidget {
  const _Heading(this.name);

  final String name;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(Space.lg, Space.sm, Space.lg, 0),
    child: Semantics(
      header: true,
      child: Text(
        name,
        style: TextStyle(
          fontSize: Font.small,
          fontWeight: FontWeight.w500,
          color: Palette.of(context).muted,
        ),
      ),
    ),
  );
}

IconData _commandIcon(String id) => switch (id) {
  'view-document' => Icons.article_outlined,
  'view-table' => Icons.table_chart_outlined,
  'view-kanban' => Icons.view_kanban_outlined,
  'view-gallery' => Icons.grid_view,
  'view-list' => Icons.view_list_outlined,
  'new-page' => Icons.add,
  'today' => Icons.today_outlined,
  'settings' => Icons.settings_outlined,
  'bin' => Icons.delete_outline,
  'history' => Icons.history,
  'move' => Icons.drive_file_move_outline,
  _ when id.startsWith('template:') => Icons.note_add_outlined,
  _ => Icons.swap_vert,
};

// One page or command; public so render-scope tests can count its rebuilds.
class ResultRow extends StatelessWidget {
  const ResultRow({
    super.key,
    required this.item,
    required this.selected,
    required this.onTap,
    required this.onMiddleClick,
    required this.onHover,
  });

  final PaletteItem item;
  final bool selected;
  final VoidCallback onTap;
  final VoidCallback onMiddleClick;
  // The pointer moved over it, so it takes the highlight.
  final VoidCallback onHover;

  @override
  Widget build(BuildContext context) {
    final colours = Palette.of(context);
    // Its group's heading says whether it is recent or a command.
    final (IconData icon, String title, String detail) = switch (item) {
      PageItem(:final title, :final snippet, :final recent) => (
        recent ? Icons.history : Icons.description_outlined,
        title.isEmpty ? 'Untitled' : title,
        snippet.replaceAll(RegExp(r'\s+'), ' ').trim(),
      ),
      CommandItem(:final command) => (_commandIcon(command.id), command.label, command.hint),
    };
    final titleText = Text(
      title,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w500, color: colours.text),
    );
    return Semantics(
      button: true,
      selected: selected,
      // A real pointer move only; rows passing under a still pointer as the list scrolls don't
      // take the highlight.
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onHover: (_) => onHover(),
        child: GestureDetector(
          onTap: onTap,
          onTertiaryTapUp: item is PageItem ? (_) => onMiddleClick() : null,
          child: Container(
            margin: const EdgeInsets.symmetric(horizontal: 6),
            padding: const EdgeInsets.symmetric(horizontal: 10),
            decoration: BoxDecoration(
              color: selected ? colours.codeFill : null,
              borderRadius: BorderRadius.circular(Space.radius),
            ),
            child: Row(
              children: [
                Icon(icon, size: 16, color: colours.muted),
                const SizedBox(width: Space.md),
                Expanded(
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      switch (item) {
                        PageItem(:final path, :final place) => Row(
                          crossAxisAlignment: CrossAxisAlignment.baseline,
                          textBaseline: TextBaseline.alphabetic,
                          children: [
                            Flexible(
                              child: MorphSource(path: path, fontSize: Font.ui, child: titleText),
                            ),
                            if (place.isNotEmpty) ...[
                              const SizedBox(width: Space.sm),
                              // Capped, so a deep place never squeezes the title out.
                              ConstrainedBox(
                                constraints: const BoxConstraints(maxWidth: 220),
                                child: Text(
                                  place,
                                  semanticsLabel: ', in $place',
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(fontSize: Font.small, color: colours.muted),
                                ),
                              ),
                            ],
                          ],
                        ),
                        CommandItem() => titleText,
                      },
                      if (detail.isNotEmpty)
                        Text(
                          detail,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(fontSize: Font.small, color: colours.muted),
                        ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
