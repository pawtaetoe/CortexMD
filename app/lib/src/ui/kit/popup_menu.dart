part of 'popup.dart';

// What a menu lists: entries that run and close it, and strips of choices that stay open.
sealed class MenuItem {
  const MenuItem();
}

// One entry of a menu: `checked` marks the current choice, `destructive` reads in red, an
// `icon` leads it, a `value` (a property's) follows it quietly, a `hint` says in a line under
// it what it does, `keys` shows the shortcut that does the same at the right, and one not
// `enabled` shows greyed out.
class MenuEntry extends MenuItem {
  const MenuEntry(
    this.label,
    this.action, {
    this.checked = false,
    this.destructive = false,
    this.icon,
    this.iconColor,
    this.enabled = true,
    this.value,
    this.hint,
    this.keys,
    this.indent = 0,
  });

  final String label;
  final VoidCallback action;
  final bool checked;
  final bool destructive;
  final IconData? icon;
  // The icon's colour where it isn't the muted one, as a calendar's swatch.
  final Color? iconColor;
  final bool enabled;
  final String? value;
  final String? hint;
  final String? keys;
  // Steps in from the menu's edge, as an outline's subheadings.
  final int indent;
}

// The width of one indent step.
const _menuIndent = Space.md;

// A group's name over its entries, as the page menu's Properties.
class MenuHeading extends MenuItem {
  const MenuHeading(this.label);

  final String label;
}

// A labelled row of choices, one chosen (the page menu's width and text size): choosing one
// runs `onChosen` at once and leaves the menu open, so the change shows behind it.
class MenuChoices<T> extends MenuItem {
  const MenuChoices({
    required this.label,
    required this.values,
    required this.nameOf,
    required this.spokenOf,
    required this.chosen,
    required this.onChosen,
  });

  final String label;
  final List<T> values;
  // The short name on the strip, and what screen readers say for it.
  final String Function(T value) nameOf;
  final String Function(T value) spokenOf;
  final T chosen;
  final ValueChanged<T> onChosen;

  Iterable<String> get _names => values.map(nameOf);

  Widget _row() => _ChoicesRow<T>(choices: this);
}

// Quiet lines at a menu's foot that say something and do nothing: `lines` at once, then
// `later`'s once read (none when it fails), as the page menu's last edited and word count.
class MenuNote extends MenuItem {
  const MenuNote({this.lines = const [], this.later});

  final List<String> lines;
  final Future<List<String>>? later;
}

class MenuNoteRows extends StatelessWidget {
  const MenuNoteRows({super.key, required this.note});

  final MenuNote note;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    Widget line(String text) => Padding(
      padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.xxs),
      child: Text(
        text,
        style: TextStyle(fontSize: Font.small, color: palette.muted, height: 1.35),
      ),
    );
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.xs),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final each in note.lines) line(each),
          if (note.later case final later?)
            FutureBuilder<List<String>>(
              future: later,
              builder: (context, read) => Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [for (final each in read.data ?? const <String>[]) line(each)],
              ),
            ),
        ],
      ),
    );
  }
}

// A menu under (or over, near the bottom) the widget at `context`, at its right edge or, with
// `fromStart`, its left; or from the window point `at` (a right-click's). Its entry's action
// runs after it closes. A null entry draws a divider. A menu taller than the room it has
// scrolls. On a phone it rises as a sheet.
Future<void> showMenuFrom(
  BuildContext context,
  List<MenuItem?> entries, {
  Offset? at,
  bool fromStart = false,
}) async {
  final MenuEntry? chosen;
  if (isPhone(context)) {
    chosen = await showSheet<MenuEntry>(context, (_) => _MenuSheet(entries: entries));
  } else {
    final overlay = Overlay.of(context).context.findRenderObject()! as RenderBox;
    final anchor = at != null ? overlay.globalToLocal(at) & Size.zero : _anchorOf(context);
    chosen = await _pop<MenuEntry>(
      context,
      label: 'Close menu',
      backdrop: Palette.clear,
      // The menu pops itself, as only it knows which way it opens.
      transition: (_, _, _, child) => child,
      builder: (_) => _Menu(anchor: anchor, fromStart: fromStart || at != null, entries: entries),
    );
  }
  chosen?.action();
}

// A menu's width: 220, or its widest entry's label or strip of choices at the reader's text size,
// within the window. A long hint or note wraps rather than widening it, and a strip goes under
// its label.
double _menuWidth(BuildContext context, List<MenuItem?> entries) {
  // As the rows' Material sets their text.
  final style = Theme.of(context).textTheme.bodyMedium!.copyWith(fontSize: Font.uiFor(context));
  final painter = TextPainter(
    textDirection: Directionality.of(context),
    textScaler: MediaQuery.textScalerOf(context),
    maxLines: 1,
  );
  double widthOf(String text, TextStyle style) {
    painter
      ..text = TextSpan(text: text, style: style)
      ..layout();
    return painter.width;
  }

  var widest = 0.0;
  for (final entry in entries) {
    if (entry is MenuChoices) {
      // The chosen one's weight, the widest, for all.
      final chosen = style.copyWith(fontWeight: FontWeight.w600);
      widest = math.max(
        widest,
        ChoiceStrip.compactWidth(entry._names.map((n) => widthOf(n, chosen))),
      );
    }
    if (entry is! MenuEntry) continue;
    final icon = entry.icon == null ? 0.0 : _menuIcon + Space.sm;
    final tick = entry.checked ? _menuIcon : 0.0;
    // The cap's padding and border, and the gap before it.
    final keys = switch (entry.keys) {
      null => 0.0,
      final shortcut => widthOf(shortcut, style.copyWith(fontSize: Font.small)) + 12 + Space.md,
    };
    final indent = entry.indent * _menuIndent;
    widest = math.max(widest, indent + widthOf(entry.label, style) + icon + tick + keys);
  }
  painter.dispose();
  // The row's padding either side, then the card's and its border.
  final width = (widest + 2 * Space.sm + 2 * Space.xs + 2).ceilToDouble();
  final room = MediaQuery.sizeOf(context).width - 2 * Space.lg;
  return math.min(math.max(_menuMinWidth, width), math.max(_menuMinWidth, room));
}

const _menuMinWidth = 220.0;
const _menuIcon = 17.0;

class _Menu extends StatelessWidget {
  const _Menu({required this.anchor, required this.fromStart, required this.entries});

  final Rect anchor;
  // Hangs right of a point or a name's start, rather than under a button's right edge.
  final bool fromStart;
  final List<MenuItem?> entries;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final width = _menuWidth(context, entries);
    final place = _Placement(
      context,
      anchor: anchor,
      width: width,
      left: fromStart ? anchor.left : anchor.right - width,
    );
    return place.place(
      context,
      // From the corner at the button's edge, the name's start or the clicked point.
      originX: fromStart ? -1 : 1,
      child: FocusScope(
        autofocus: true,
        child: Semantics(
          scopesRoute: true,
          explicitChildNodes: true,
          label: 'Menu',
          child: Container(
            padding: const EdgeInsets.all(Space.xs),
            decoration: BoxDecoration(
              color: palette.raised,
              borderRadius: BorderRadius.circular(Space.radiusLg),
              border: Border.all(color: palette.border),
              boxShadow: Elevation.raised(palette),
            ),
            // A dialog route has no Material of its own: without one, text falls back
            // to the debug style (yellow underlines).
            child: Material(
              type: MaterialType.transparency,
              child: ConstrainedBox(
                // Less the card's padding and border.
                constraints: BoxConstraints(maxHeight: place.room - 10),
                child: _MenuBody(entries: entries),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

// A phone's menu: the same rows in a sheet from the bottom, the chosen one ticked.
class _MenuSheet extends StatelessWidget {
  const _MenuSheet({required this.entries});

  final List<MenuItem?> entries;

  @override
  Widget build(BuildContext context) => Semantics(
    scopesRoute: true,
    explicitChildNodes: true,
    label: 'Menu',
    child: SafeArea(
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.md),
        child: _MenuBody(entries: entries),
      ),
    ),
  );
}

// A menu's rows, scrolling when taller than their room. Up and Down move through the
// entries that are on, round from the last to the first; Home and End jump to the ends;
// Escape closes.
class _MenuBody extends StatefulWidget {
  const _MenuBody({required this.entries});

  final List<MenuItem?> entries;

  @override
  State<_MenuBody> createState() => _MenuBodyState();
}

class _MenuBodyState extends State<_MenuBody> {
  // One per entry, null for the rest, so a row keeps its node across builds.
  late final _nodes = [
    for (final entry in widget.entries)
      entry is MenuEntry ? FocusNode(debugLabel: entry.label) : null,
  ];

  // The entries the keyboard stops on, in order.
  List<FocusNode> get _stops => [
    for (final (at, entry) in widget.entries.indexed)
      if (entry is MenuEntry && entry.enabled) _nodes[at]!,
  ];

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (_stops case [final first, ...]) first.requestFocus();
    });
  }

  @override
  void dispose() {
    for (final node in _nodes) {
      node?.dispose();
    }
    super.dispose();
  }

  void _focus(FocusNode node, ScrollPositionAlignmentPolicy policy) {
    node.requestFocus();
    if (node.context case final row?) Scrollable.ensureVisible(row, alignmentPolicy: policy);
  }

  void _move(int by) {
    final stops = _stops;
    if (stops.isEmpty) return;
    final at = stops.indexWhere((node) => node.hasFocus);
    final next = at < 0 ? (by > 0 ? 0 : stops.length - 1) : (at + by) % stops.length;
    _focus(
      stops[next],
      by > 0
          ? ScrollPositionAlignmentPolicy.keepVisibleAtEnd
          : ScrollPositionAlignmentPolicy.keepVisibleAtStart,
    );
  }

  void _end(bool last) {
    final stops = _stops;
    if (stops.isEmpty) return;
    _focus(
      last ? stops.last : stops.first,
      last
          ? ScrollPositionAlignmentPolicy.keepVisibleAtEnd
          : ScrollPositionAlignmentPolicy.keepVisibleAtStart,
    );
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.arrowDown): () => _move(1),
        const SingleActivator(LogicalKeyboardKey.arrowUp): () => _move(-1),
        const SingleActivator(LogicalKeyboardKey.home): () => _end(false),
        const SingleActivator(LogicalKeyboardKey.end): () => _end(true),
        const SingleActivator(LogicalKeyboardKey.escape): () => Navigator.of(context).pop(),
      },
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final (at, entry) in widget.entries.indexed)
              switch (entry) {
                null => Divider(
                  height: 11,
                  thickness: 1,
                  indent: Space.sm,
                  endIndent: Space.sm,
                  color: palette.border,
                ),
                MenuEntry() => _MenuRow(entry: entry, focusNode: _nodes[at]!),
                MenuChoices() => entry._row(),
                MenuNote() => MenuNoteRows(note: entry),
                MenuHeading(:final label) => Padding(
                  padding: const EdgeInsets.fromLTRB(Space.sm, Space.tight, Space.sm, Space.xxs),
                  child: Semantics(
                    header: true,
                    child: Text(
                      label,
                      style: TextStyle(
                        fontSize: Font.small,
                        fontWeight: FontWeight.w500,
                        color: palette.muted,
                      ),
                    ),
                  ),
                ),
              },
          ],
        ),
      ),
    );
  }
}

class _MenuRow extends StatelessWidget {
  const _MenuRow({required this.entry, required this.focusNode});

  final MenuEntry entry;
  final FocusNode focusNode;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final colour = !entry.enabled
        ? palette.faint
        : entry.destructive
        ? palette.error
        : palette.text;
    // Pressable says whether it is on; one node, with the tick, for screen readers.
    return Semantics(
      checked: entry.checked ? true : null,
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: minHit(context)),
        child: Pressable(
          focusNode: focusNode,
          onPressed: entry.enabled ? () => Navigator.of(context).pop(entry) : null,
          // A finger's height on a phone.
          padding: EdgeInsets.fromLTRB(
            Space.sm + entry.indent * _menuIndent,
            isPhone(context) ? 13 : 7,
            Space.sm,
            isPhone(context) ? 13 : 7,
          ),
          child: Row(
            children: [
              if (entry.icon case final icon?) ...[
                KitIcon(
                  icon,
                  size: _menuIcon,
                  color: entry.enabled ? entry.iconColor ?? palette.muted : palette.faint,
                ),
                const SizedBox(width: Space.sm),
              ],
              Expanded(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    // Whole, as names can differ only at their ends.
                    Text(
                      entry.label,
                      style: TextStyle(fontSize: Font.uiFor(context), color: colour),
                    ),
                    if (entry.hint case final hint?)
                      Text(
                        hint,
                        style: TextStyle(fontSize: Font.small, color: palette.muted, height: 1.3),
                      ),
                  ],
                ),
              ),
              if (entry.value case final value?) ...[
                const SizedBox(width: Space.sm),
                // Shrinks before the label does.
                Flexible(
                  child: Text(
                    value,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: Font.small, color: palette.muted),
                  ),
                ),
              ],
              // A phone has no keyboard to press them on.
              if (entry.keys case final keys? when !isPhone(context)) ...[
                const SizedBox(width: Space.md),
                KeyCap(keys),
              ],
              if (entry.checked) Icon(AppIcons.chosen, size: _menuIcon, color: palette.accent),
            ],
          ),
        ),
      ),
    );
  }
}

// A strip of choices in a menu: its label, then the choices; the chosen one moves at once.
class _ChoicesRow<T> extends StatefulWidget {
  const _ChoicesRow({required this.choices});

  final MenuChoices<T> choices;

  @override
  State<_ChoicesRow<T>> createState() => _ChoicesRowState<T>();
}

class _ChoicesRowState<T> extends State<_ChoicesRow<T>> {
  late T _chosen = widget.choices.chosen;

  void _choose(T value) {
    setState(() => _chosen = value);
    widget.choices.onChosen(value);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final choices = widget.choices;
    return Padding(
      padding: EdgeInsets.symmetric(
        horizontal: Space.sm,
        vertical: isPhone(context) ? Space.tight : 3,
      ),
      // The strip goes under its label when the two don't fit side by side.
      child: Wrap(
        alignment: WrapAlignment.spaceBetween,
        crossAxisAlignment: WrapCrossAlignment.center,
        runSpacing: Space.xs,
        children: [
          Text(
            choices.label,
            style: TextStyle(fontSize: Font.uiFor(context), color: palette.text),
          ),
          // Shrinks only where even a line of its own is too narrow (very large text).
          FittedBox(
            fit: BoxFit.scaleDown,
            child: ChoiceStrip<T>(
              label: choices.label,
              values: choices.values,
              nameOf: choices.nameOf,
              spokenOf: choices.spokenOf,
              chosen: _chosen,
              onChosen: _choose,
              compact: true,
            ),
          ),
        ],
      ),
    );
  }
}
