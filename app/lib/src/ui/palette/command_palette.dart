// The command palette (Ctrl+K, ⌘K on macOS, docs/03 §4 item 6): recent pages and commands, and a search
// box over app-core's search. It pops open and closed on `Motion.popSpring` (a fade alone
// under reduced motion, or on a phone); ↑/↓ or the pointer select, Enter opens or runs
// (before a search answers, the top result once it does), Esc closes. Results sit under
// Recent, Pages and Commands headings.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../state/palette_state.dart';
import '../../state/tabs_state.dart';
import '../keys.dart';
import '../kit/app_icon_button.dart';
import '../kit/app_icons.dart';
import '../kit/chosen_row.dart';
import '../layout.dart';
import '../kit/key_cap.dart';
import '../kit/match_text.dart';
import '../kit/motion.dart';
import '../kit/selector.dart';
import '../title_morph.dart';
import '../kit/tokens.dart';

const _panelWidth = 620.0;
const _fieldName = 'Search pages and commands';
const _resultExtent = 52.0;
const _headingExtent = 28.0;
// A line's height as a share of its text size.
const _line = 1.25;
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
        builder: (shown) =>
            CommandPalette(palette: palette, onOpen: onOpen, shown: shown, fullScreen: fullScreen),
      ),
    );
  }
}

// Runs the palette's pop and keeps it up while it closes, then takes it away.
class _PaletteMotion extends StatefulWidget {
  const _PaletteMotion({required this.open, required this.builder});

  final bool open;
  final Widget Function(Animation<double> shown) builder;

  @override
  State<_PaletteMotion> createState() => _PaletteMotionState();
}

class _PaletteMotionState extends State<_PaletteMotion> with SingleTickerProviderStateMixin {
  late final _motion = AnimationController(vsync: this, value: widget.open ? 1 : 0)
    ..addStatusListener(_settled);

  @override
  void didUpdateWidget(_PaletteMotion old) {
    super.didUpdateWidget(old);
    if (widget.open == old.open) return;
    final target = widget.open ? 1.0 : 0.0;
    // Reduced motion: a short, even fade, from where it shows.
    if (Motion.reduced(context)) {
      _motion.animateTo(target, duration: Motion.overlay, curve: Curves.linear);
      return;
    }
    // From where it shows, at the speed it has, so a quick close or reopen turns smoothly.
    _motion.animateWith(Motion.pop(_motion.value, target, _motion.velocity));
  }

  // Taken away once closed.
  void _settled(AnimationStatus status) {
    if (_motion.value == 0) setState(() {});
  }

  @override
  void dispose() {
    _motion.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (!widget.open && !_motion.isAnimating && _motion.value == 0) {
      return const SizedBox.shrink();
    }
    return IgnorePointer(ignoring: !widget.open, child: widget.builder(_motion));
  }
}

class CommandPalette extends StatefulWidget {
  const CommandPalette({
    super.key,
    required this.palette,
    required this.onOpen,
    required this.shown,
    this.fullScreen = false,
  });

  final PaletteState palette;
  final PageOpener onOpen;
  // How far it has popped open: its panel grows with it and the rest fades with it.
  final Animation<double> shown;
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

  void _move(int by) {
    _palette.move(by);
    final item = _palette.chosen;
    if (item == null) return;
    sayChosen(context, item.name, _palette.selected.value, _palette.results.value.items.length);
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return KeyEventResult.ignored;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown:
        _move(1);
      case LogicalKeyboardKey.arrowUp:
        _move(-1);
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
    skipTraversal: true,
    // No ring: the caret is always here while the panel is open.
    child: Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.xs),
      // The hint is no name for a screen reader once words are typed, so the field has its own.
      child: Semantics(
        label: _fieldName,
        child: TextField(
          controller: _query,
          focusNode: _focus,
          onChanged: _palette.search,
          textInputAction: TextInputAction.search,
          style: TextStyle(fontSize: Font.body, color: colours.text),
          decoration: InputDecoration(
            hintText: _fieldName,
            hintStyle: TextStyle(color: colours.faint),
            border: InputBorder.none,
            prefixIcon: leading ?? Icon(AppIcons.search, size: 20, color: colours.muted),
            contentPadding: const EdgeInsets.symmetric(
              horizontal: Space.lg - Space.xs,
              vertical: 14 - Space.xs,
            ),
          ),
        ),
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
            leading: AppIconButton(label: 'Back', onPressed: _palette.hide, icon: AppIcons.back),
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
    if (widget.fullScreen) return FadeTransition(opacity: widget.shown, child: _screen(colours));
    return Stack(
      children: [
        Positioned.fill(
          child: GestureDetector(
            onTap: _palette.hide,
            child: FadeTransition(
              opacity: widget.shown,
              child: ColoredBox(color: colours.backdrop),
            ),
          ),
        ),
        Align(
          alignment: const Alignment(0, -0.76),
          child: PopIn(
            progress: widget.shown,
            origin: Alignment.topCenter,
            towards: 1,
            child: Semantics(
              scopesRoute: true,
              namesRoute: true,
              explicitChildNodes: true,
              label: 'Command palette',
              // Keeps Tab off the page behind.
              child: FocusScope(
                child: Container(
                  width: _panelWidth,
                  margin: const EdgeInsets.all(Space.lg),
                  decoration: BoxDecoration(
                    color: colours.raised,
                    borderRadius: BorderRadius.circular(Space.radiusLg),
                    border: Border.all(color: colours.border),
                    boxShadow: Elevation.overlay(colours),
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
                        // Shrinks to the window, so large text scrolls the list.
                        Flexible(
                          child: _Results(palette: _palette, onChoose: _choose),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class _Results extends StatefulWidget {
  const _Results({required this.palette, required this.onChoose, this.fill = false});

  final PaletteState palette;
  final void Function(PaletteItem item, [OpenIn where]) onChoose;
  // Whether the list takes all the height it is given, as a phone's Search does.
  final bool fill;

  @override
  State<_Results> createState() => _ResultsState();
}

class _ResultsState extends State<_Results> {
  final _scroll = ScrollController();
  // The pointer took the highlight, so the list stays where it is.
  var _byPointer = false;

  PaletteState get _palette => widget.palette;

  @override
  void initState() {
    super.initState();
    _palette.selected.addListener(_selectionMoved);
    _palette.results.addListener(_selectionMoved);
  }

  @override
  void dispose() {
    _palette.selected.removeListener(_selectionMoved);
    _palette.results.removeListener(_selectionMoved);
    _scroll.dispose();
    super.dispose();
  }

  void _selectionMoved() {
    if (_byPointer) {
      _byPointer = false;
      return;
    }
    // After the frame, so new results are laid out first.
    WidgetsBinding.instance.addPostFrameCallback((_) => _reveal());
  }

  void _hover(int index) {
    if (_palette.selected.value == index) return;
    _byPointer = true;
    _palette.selected.value = index;
  }

  // Rows grow by what their lines grow at the reader's text size, so none is cut off.
  (double result, double heading) _extents() {
    final scaler = MediaQuery.textScalerOf(context);
    double grown(double extent, double text) => extent + (scaler.scale(text) - text) * _line;
    return (grown(_resultExtent, Font.ui + Font.small), grown(_headingExtent, Font.small));
  }

  // Scrolls just far enough to show the selected row whole, with its heading when it leads.
  void _reveal() {
    if (!mounted || !_scroll.hasClients) return;
    final rows = _rowsOf(_palette.results.value.items);
    final at = rows.indexOf(_palette.selected.value);
    if (at < 0) return;
    final (resultExtent, headingExtent) = _extents();
    double offsetOf(int row) => rows
        .take(row)
        .fold(Space.tight, (sum, each) => sum + (each is String ? headingExtent : resultExtent));
    final lead = at > 0 && rows[at - 1] is String ? at - 1 : at;
    // The first and last rows bring the list's padding with them.
    final top = lead == 0 ? 0.0 : offsetOf(lead);
    final bottom = offsetOf(at) + resultExtent + (at == rows.length - 1 ? Space.tight : 0);
    final position = _scroll.position;
    final double target;
    if (top < position.pixels) {
      target = top;
    } else if (bottom > position.pixels + position.viewportDimension) {
      target = bottom - position.viewportDimension;
    } else {
      return;
    }
    // Its own sum, as the list only estimates its length until it has laid out every row.
    final end = offsetOf(rows.length) + Space.tight - position.viewportDimension;
    final clamped = target.clamp(0.0, end < 0 ? 0.0 : end);
    if (Motion.reduced(context)) {
      _scroll.jumpTo(clamped);
    } else {
      _scroll.animateTo(clamped, duration: Motion.overlay, curve: Motion.curve);
    }
  }

  @override
  Widget build(BuildContext context) {
    final colours = Palette.of(context);
    final words = TextStyle(fontSize: Font.ui, color: colours.muted);
    final (resultExtent, headingExtent) = _extents();
    final fill = widget.fill;
    return ValueListenableBuilder<PaletteResults>(
      valueListenable: _palette.results,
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
        final rows = _rowsOf(items);
        final list = ListView.builder(
          controller: _scroll,
          shrinkWrap: !fill,
          padding: const EdgeInsets.symmetric(vertical: Space.tight),
          itemExtentBuilder: (row, _) =>
              row >= rows.length ? null : (rows[row] is String ? headingExtent : resultExtent),
          itemCount: rows.length,
          // A drag through a phone's results puts its keyboard away.
          keyboardDismissBehavior: fill
              ? ScrollViewKeyboardDismissBehavior.onDrag
              : ScrollViewKeyboardDismissBehavior.manual,
          itemBuilder: (context, row) => switch (rows[row]) {
            final String group => _Heading(group),
            final int index => ValueSelector<int, bool>(
              listenable: _palette.selected,
              select: (selected) => selected == index,
              builder: (context, selected, _) => ResultRow(
                item: items[index],
                query: results.query,
                selected: selected,
                onTap: () => widget.onChoose(items[index], clickIntent()),
                onMiddleClick: () => widget.onChoose(items[index], clickIntent(middle: true)),
                onHover: () => _hover(index),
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
                padding: const EdgeInsets.fromLTRB(Space.lg, 14, Space.lg, Space.tight),
                child: Semantics(liveRegion: true, child: hint),
              ),
            if (items.isNotEmpty)
              fill
                  ? Expanded(child: list)
                  : Flexible(
                      child: ConstrainedBox(
                        constraints: BoxConstraints(
                          maxHeight: resultExtent * _shownResults + headingExtent * 2 + Space.md,
                        ),
                        child: list,
                      ),
                    ),
          ],
        );
      },
    );
  }
}

// Each group's heading, then its items' indexes.
List<Object> _rowsOf(List<PaletteItem> items) {
  final rows = <Object>[];
  for (final (index, item) in items.indexed) {
    final group = _groupOf(item);
    if (index == 0 || _groupOf(items[index - 1]) != group) rows.add(group);
    rows.add(index);
  }
  return rows;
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
          color: Palette.of(context).faint,
        ),
      ),
    ),
  );
}

IconData _commandIcon(String id) => switch (id) {
  'view-document' => AppIcons.documentView,
  'view-table' => AppIcons.tableView,
  'view-kanban' => AppIcons.boardView,
  'view-gallery' => AppIcons.galleryView,
  'view-list' => AppIcons.listView,
  'new-page' => AppIcons.newPage,
  'new-task' => AppIcons.newTask,
  'new-event' => AppIcons.newEvent,
  'share' => AppIcons.share,
  'rename' => AppIcons.rename,
  'duplicate' => AppIcons.duplicate,
  'move-to-bin' => AppIcons.delete,
  'theme-dark' => AppIcons.themeDark,
  'theme-light' => AppIcons.themeLight,
  'today' => AppIcons.today,
  'settings' => AppIcons.settings,
  'bin' => AppIcons.bin,
  'history' => AppIcons.history,
  'move' => AppIcons.move,
  _ when id.startsWith('template:') => AppIcons.newFromTemplate,
  _ => AppIcons.command,
};

// One page or command; public so render-scope tests can count its rebuilds.
class ResultRow extends StatelessWidget {
  const ResultRow({
    super.key,
    required this.item,
    required this.query,
    required this.selected,
    required this.onTap,
    required this.onMiddleClick,
    required this.onHover,
  });

  final PaletteItem item;
  final String query;
  final bool selected;
  final VoidCallback onTap;
  final VoidCallback onMiddleClick;
  // The pointer moved over it, so it takes the highlight.
  final VoidCallback onHover;

  @override
  Widget build(BuildContext context) {
    final colours = Palette.of(context);
    // Its group's heading says whether it is recent or a command.
    final (IconData icon, String detail) = switch (item) {
      PageItem(:final snippet, :final recent) => (
        recent ? AppIcons.recent : AppIcons.page,
        snippet.replaceAll(RegExp(r'\s+'), ' ').trim(),
      ),
      CommandItem(:final command) => (_commandIcon(command.id), command.hint),
    };
    final titleText = MatchText(
      item.name,
      query: query,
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
        // Not a Pressable: focus stays in the search field, whose arrows and Enter pick rows.
        child: GestureDetector(
          onTap: onTap,
          onTertiaryTapUp: item is PageItem ? (_) => onMiddleClick() : null,
          child: Container(
            margin: const EdgeInsets.symmetric(horizontal: Space.tight),
            decoration: BoxDecoration(
              color: selected ? colours.selected : null,
              borderRadius: BorderRadius.circular(Space.radius),
            ),
            child: ChosenBar(
              chosen: selected,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: Space.snug),
                child: Row(
                  children: [
                    Icon(icon, size: 18, color: colours.muted),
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
                                  child: MorphSource(
                                    path: path,
                                    fontSize: Font.ui,
                                    child: titleText,
                                  ),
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
                            MatchText(
                              detail,
                              query: query,
                              style: TextStyle(fontSize: Font.small, color: colours.muted),
                            ),
                        ],
                      ),
                    ),
                    // A phone has no keyboard to press them on.
                    if (item case CommandItem(command: PaletteCommand(:final keys?))
                        when !isPhone(context)) ...[
                      const SizedBox(width: Space.md),
                      KeyCap(keys),
                    ],
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
