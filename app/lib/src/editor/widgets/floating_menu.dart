// The pieces the editor's floating menus share: a raised card placed by a point on the page
// (below it, or above when there is no room), popping open on `Motion.popSpring` from the
// edge nearest that point, and a list of entries driven by the keyboard or the pointer.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';

import '../../ui/kit/app_icons.dart';
import '../../ui/layout.dart';
import '../../ui/kit/chosen_row.dart';
import '../../ui/kit/motion.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/tokens.dart';

// `child` placed under `anchor` (in the layer's coordinates), or over it when it doesn't
// fit below, kept inside the layer. It pops open as it first shows.
class Anchored extends StatefulWidget {
  const Anchored({super.key, required this.anchor, required this.child, this.above = false});

  final Rect anchor;
  final Widget child;
  // Above the anchor first (the formatting toolbar).
  final bool above;

  @override
  State<Anchored> createState() => _AnchoredState();
}

class _AnchoredState extends State<Anchored> with SingleTickerProviderStateMixin {
  late final _pop = AnimationController(vsync: this)..animateWith(Motion.pop(0, 1, 0));

  @override
  void dispose() {
    _pop.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => _AnchoredBox(
    anchor: widget.anchor,
    above: widget.above,
    progress: _pop,
    reduced: Motion.reduced(context),
    child: widget.child,
  );
}

class _AnchoredBox extends SingleChildRenderObjectWidget {
  const _AnchoredBox({
    required this.anchor,
    required this.above,
    required this.progress,
    required this.reduced,
    super.child,
  });

  final Rect anchor;
  final bool above;
  final Animation<double> progress;
  final bool reduced;

  @override
  _RenderAnchored createRenderObject(BuildContext context) =>
      _RenderAnchored(anchor, above, progress, reduced);

  @override
  void updateRenderObject(BuildContext context, _RenderAnchored box) => box
    ..anchor = anchor
    ..above = above
    ..progress = progress
    ..reduced = reduced;
}

// Places its child by the anchor, and paints the pop from the edge it placed it at: only
// its paint changes as the pop plays, so nothing lays out again.
class _RenderAnchored extends RenderShiftedBox {
  _RenderAnchored(this._anchor, this._above, this._progress, this._reduced) : super(null);

  static const _gap = 6.0;

  Rect _anchor;
  set anchor(Rect value) {
    if (value == _anchor) return;
    _anchor = value;
    markNeedsLayout();
  }

  bool _above;
  set above(bool value) {
    if (value == _above) return;
    _above = value;
    markNeedsLayout();
  }

  Animation<double> _progress;
  set progress(Animation<double> value) {
    if (value == _progress) return;
    if (attached) _progress.removeListener(markNeedsPaint);
    _progress = value;
    if (attached) _progress.addListener(markNeedsPaint);
    markNeedsPaint();
  }

  bool _reduced;
  set reduced(bool value) {
    if (value == _reduced) return;
    _reduced = value;
    markNeedsPaint();
  }

  // Whether the last layout put the child over the anchor.
  var _placedOver = false;
  final _fade = LayerHandle<OpacityLayer>();
  final _grow = LayerHandle<TransformLayer>();

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _progress.addListener(markNeedsPaint);
  }

  @override
  void detach() {
    _progress.removeListener(markNeedsPaint);
    super.detach();
  }

  @override
  void dispose() {
    _fade.layer = null;
    _grow.layer = null;
    super.dispose();
  }

  @override
  void performLayout() {
    size = constraints.biggest;
    final child = this.child;
    if (child == null) return;
    // No wider than the room between the margins it is placed in.
    final room = constraints.loosen().deflate(const EdgeInsets.symmetric(horizontal: Space.sm));
    child.layout(room, parentUsesSize: true);
    final card = child.size;
    final x = _anchor.left.clamp(
      Space.sm,
      (size.width - card.width - Space.sm).clamp(Space.sm, double.infinity),
    );
    final below = _anchor.bottom + _gap;
    final over = _anchor.top - _gap - card.height;
    final fitsBelow = below + card.height <= size.height - Space.sm;
    final fitsAbove = over >= Space.sm;
    _placedOver = _above ? (fitsAbove || !fitsBelow) : !fitsBelow && fitsAbove;
    final y = _placedOver ? over : below;
    (child.parentData! as BoxParentData).offset = Offset(
      x,
      y.clamp(0, (size.height - card.height).clamp(0, double.infinity)),
    );
  }

  // The pop's transform as it shows now, about the point on the card's edge nearest the
  // anchor; null once settled or under reduced motion.
  Matrix4? _grown() {
    final child = this.child;
    final t = _progress.value;
    if (child == null || t >= 1 || _reduced) return null;
    final at = (child.parentData! as BoxParentData).offset;
    final pivot =
        at +
        Offset(
          (_anchor.left - at.dx).clamp(0, child.size.width),
          _placedOver ? child.size.height : 0,
        );
    return Matrix4.translationValues(pivot.dx, pivot.dy, 0)
      ..multiply(Motion.popTransform(t, _placedOver ? -1 : 1))
      ..translateByDouble(-pivot.dx, -pivot.dy, 0, 1);
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    if (child == null) return;
    final t = _progress.value;
    if (t >= 1) {
      _fade.layer = null;
      _grow.layer = null;
      return super.paint(context, offset);
    }
    final alpha = (Motion.popOpacity(t) * 255).round();
    _fade.layer = context.pushOpacity(offset, alpha, (context, offset) {
      final grown = _grown();
      if (grown == null) return super.paint(context, offset);
      _grow.layer = context.pushTransform(
        needsCompositing,
        offset,
        grown,
        super.paint,
        oldLayer: _grow.layer,
      );
    }, oldLayer: _fade.layer);
  }

  // Where the child shows, the pop included, so positions on screen match what's painted.
  @override
  void applyPaintTransform(RenderBox child, Matrix4 transform) {
    if (_grown() case final grown?) transform.multiply(grown);
    super.applyPaintTransform(child, transform);
  }
}

// A raised card with the app's border, radius and shadow.
class MenuCard extends StatelessWidget {
  const MenuCard({super.key, required this.child, this.width = 260, this.maxHeight = 340});

  final Widget child;
  final double? width;
  final double maxHeight;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      width: width,
      constraints: BoxConstraints(maxHeight: maxHeight),
      decoration: BoxDecoration(
        color: palette.raised,
        border: Border.all(color: palette.border),
        borderRadius: BorderRadius.circular(Space.radius),
        boxShadow: Elevation.raised(palette),
      ),
      padding: const EdgeInsets.all(Space.xs),
      child: Material(type: MaterialType.transparency, child: child),
    );
  }
}

@immutable
class MenuEntry {
  const MenuEntry(
    this.label, {
    this.icon,
    this.hint,
    this.checked = false,
    this.onPick,
    this.danger = false,
    this.enabled = true,
  }) : heading = false;

  // A group's name above its entries; never highlighted or picked.
  const MenuEntry.heading(this.label)
    : icon = null,
      hint = null,
      checked = false,
      onPick = null,
      danger = false,
      enabled = false,
      heading = true;

  final String label;
  final IconData? icon;
  // A shortcut or note to the right.
  final String? hint;
  final bool checked;
  final VoidCallback? onPick;
  final bool danger;
  // One that can't apply shows greyed out and is skipped.
  final bool enabled;
  final bool heading;

  bool get pickable => enabled && !heading;
}

// The first entry from `from` stepping by `step` that can be picked, round the ends; `from`
// when none can.
int nextPickable(List<MenuEntry> entries, int from, int step) {
  final count = entries.length;
  for (var tried = 1; tried <= count; tried++) {
    final at = (from + step * tried) % count;
    if (entries[at].pickable) return at;
  }
  return from;
}

// Says entry `index` and its place among those that can be picked.
void _sayEntry(BuildContext context, List<MenuEntry> entries, int index) {
  if (index < 0 || index >= entries.length || !entries[index].pickable) return;
  final before = entries.take(index).where((entry) => entry.pickable).length;
  final count = entries.where((entry) => entry.pickable).length;
  sayChosen(context, entries[index].label, before, count);
}

bool _sameEntries(List<MenuEntry> one, List<MenuEntry> other) =>
    listEquals([for (final entry in one) entry.label], [for (final entry in other) entry.label]);

// Entries with one highlighted; the pointer highlights and picks too. The one the arrow keys
// move to is scrolled into view and read out.
class MenuList extends StatefulWidget {
  const MenuList({
    super.key,
    required this.entries,
    required this.index,
    required this.onHighlight,
    required this.onPick,
    this.heading,
    this.empty = 'Nothing matches',
  });

  final List<MenuEntry> entries;
  final int index;
  final ValueChanged<int> onHighlight;
  final ValueChanged<int> onPick;
  final String? heading;
  final String empty;

  @override
  State<MenuList> createState() => _MenuListState();
}

class _MenuListState extends State<MenuList> {
  // Finds the row to scroll to.
  final _rows = <int, GlobalKey>{};
  // The pointer took the highlight, so the list stays where it is and says nothing.
  var _byPointer = false;

  @override
  void didUpdateWidget(MenuList old) {
    super.didUpdateWidget(old);
    final byPointer = _byPointer;
    _byPointer = false;
    if (byPointer || widget.index == old.index) return;
    // After the frame, so new entries are laid out first.
    WidgetsBinding.instance.addPostFrameCallback((_) => _reveal());
    // Typing changes the entries, and is heard as it is typed.
    if (_sameEntries(widget.entries, old.entries)) {
      _sayEntry(context, widget.entries, widget.index);
    }
  }

  // Scrolls just far enough to show the highlighted row whole.
  void _reveal() {
    final row = _rows[widget.index]?.currentContext;
    if (row == null) return;
    for (final edge in const [
      ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
      ScrollPositionAlignmentPolicy.keepVisibleAtStart,
    ]) {
      Scrollable.ensureVisible(row, alignmentPolicy: edge);
    }
  }

  void _hover(int at) {
    if (at == widget.index) return;
    _byPointer = true;
    widget.onHighlight(at);
  }

  @override
  Widget build(BuildContext context) {
    final MenuList(:entries, :heading) = widget;
    final palette = Palette.of(context);
    final small = TextStyle(fontSize: Font.small, color: palette.faint);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (heading != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.sm, Space.xs, Space.sm, Space.xs),
            child: Text(heading, style: small),
          ),
        if (entries.isEmpty)
          Padding(
            padding: const EdgeInsets.all(Space.sm),
            child: Text(widget.empty, style: small),
          ),
        // Every row is built, as the arrows go round from the last to the first.
        Flexible(
          child: SingleChildScrollView(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final (at, entry) in entries.indexed)
                  _EntryRow(
                    key: _rows.putIfAbsent(at, GlobalKey.new),
                    entry: entry,
                    highlighted: at == widget.index,
                    onHover: () => _hover(at),
                    onTap: () => widget.onPick(at),
                  ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class _EntryRow extends StatelessWidget {
  const _EntryRow({
    super.key,
    required this.entry,
    required this.highlighted,
    required this.onHover,
    required this.onTap,
  });

  final MenuEntry entry;
  final bool highlighted;
  final VoidCallback onHover;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    if (entry.heading) {
      return Semantics(
        header: true,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(Space.sm, Space.sm, Space.sm, Space.xxs),
          child: Text(
            entry.label,
            style: TextStyle(
              fontSize: Font.small,
              fontWeight: FontWeight.w500,
              color: palette.faint,
            ),
          ),
        ),
      );
    }
    final minHeight = minHit(context);
    if (!entry.enabled) {
      return Semantics(
        button: true,
        enabled: false,
        label: entry.label,
        excludeSemantics: true,
        child: ConstrainedBox(
          constraints: BoxConstraints(minHeight: minHeight),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.tight),
            child: Row(
              children: [
                if (entry.icon != null) ...[
                  Icon(entry.icon, size: 16, color: palette.faint),
                  const SizedBox(width: Space.sm),
                ],
                Expanded(
                  child: Text(
                    entry.label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: Font.ui, color: palette.faint),
                  ),
                ),
              ],
            ),
          ),
        ),
      );
    }
    final color = entry.danger ? palette.error : palette.text;
    // One row is lit, by the pointer or the keys; a resting pointer doesn't light another.
    final fill = highlighted ? palette.hover : palette.hover.withAlpha(0);
    // The menu's own highlight and keys drive the rows, so a row never takes the focus.
    return ExcludeFocus(
      child: Semantics(
        selected: highlighted,
        checked: entry.checked ? true : null,
        child: MouseRegion(
          // Not `onEnter`, which a row scrolled under a resting mouse sets off too.
          onHover: (_) => onHover(),
          child: ConstrainedBox(
            constraints: BoxConstraints(minHeight: minHeight),
            child: ChosenBar(
              chosen: highlighted,
              child: Pressable(
                onPressed: onTap,
                label: entry.label,
                fill: fill,
                hoverFill: fill,
                padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.tight),
                growHit: false,
                child: ExcludeSemantics(
                  child: Row(
                    children: [
                      if (entry.icon != null) ...[
                        Icon(
                          entry.icon,
                          size: 16,
                          color: entry.danger ? palette.error : palette.muted,
                        ),
                        const SizedBox(width: Space.sm),
                      ],
                      Expanded(
                        child: Text(
                          entry.label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(fontSize: Font.ui, color: color),
                        ),
                      ),
                      if (entry.checked) Icon(AppIcons.chosen, size: 15, color: palette.accent),
                      if (entry.hint != null)
                        Text(
                          entry.hint!,
                          style: TextStyle(fontSize: Font.small, color: palette.faint),
                        ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

// A menu that holds the keyboard focus itself: arrows move, Enter picks, Esc closes.
class KeyboardMenu extends StatefulWidget {
  const KeyboardMenu({
    super.key,
    required this.entries,
    required this.onClose,
    this.heading,
    this.width = 240,
    this.maxHeight = 340,
  });

  final List<MenuEntry> entries;
  final VoidCallback onClose;
  final String? heading;
  // At the normal text size; it grows with it.
  final double width;
  final double maxHeight;

  @override
  State<KeyboardMenu> createState() => _KeyboardMenuState();
}

class _KeyboardMenuState extends State<KeyboardMenu> {
  final _focus = FocusNode(debugLabel: 'menu');

  // Headings and entries that can't apply are passed over.
  late var _index = widget.entries.isEmpty || widget.entries.first.pickable
      ? 0
      : nextPickable(widget.entries, 0, 1);

  // Takes the focus from the line it was opened on, which `autofocus` doesn't. Not from a tap,
  // which would put the on-screen keyboard away.
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || FocusManager.instance.highlightMode == FocusHighlightMode.touch) return;
      _focus.requestFocus();
      _sayEntry(context, widget.entries, _index);
    });
  }

  // Entries that arrive late, as spelling suggestions, put another under the highlight.
  @override
  void didUpdateWidget(KeyboardMenu old) {
    super.didUpdateWidget(old);
    if (_focus.hasFocus && !_sameEntries(widget.entries, old.entries)) {
      _sayEntry(context, widget.entries, _index);
    }
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  void _pick(int at) {
    final entry = widget.entries[at];
    if (!entry.pickable) return;
    widget.onClose();
    entry.onPick?.call();
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    final count = widget.entries.length;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown when count > 0:
        setState(() => _index = nextPickable(widget.entries, _index, 1));
      case LogicalKeyboardKey.arrowUp when count > 0:
        setState(() => _index = nextPickable(widget.entries, _index, -1));
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter || LogicalKeyboardKey.space
          when count > 0:
        _pick(_index);
      case LogicalKeyboardKey.escape:
        widget.onClose();
      // Would leave the menu open behind the focus.
      case LogicalKeyboardKey.f6:
        break;
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: 'Menu',
    child: Focus(
      focusNode: _focus,
      autofocus: true,
      onKeyEvent: _key,
      child: MenuCard(
        width: MediaQuery.textScalerOf(context).scale(widget.width),
        maxHeight: widget.maxHeight,
        child: MenuList(
          entries: widget.entries,
          index: _index,
          heading: widget.heading,
          onHighlight: (at) {
            if (widget.entries[at].pickable) setState(() => _index = at);
          },
          onPick: _pick,
        ),
      ),
    ),
  );
}
