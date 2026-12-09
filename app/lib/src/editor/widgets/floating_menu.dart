// The pieces the editor's floating menus share: a raised card placed by a point on the page
// (below it, or above when there is no room), fading and growing in over 120 ms, and a
// list of entries driven by the keyboard or the pointer.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../ui/motion.dart';
import '../../ui/tokens.dart';

// `child` placed under `anchor` (in the layer's coordinates), or over it when it doesn't
// fit below, kept inside the layer.
class Anchored extends StatelessWidget {
  const Anchored({super.key, required this.anchor, required this.child, this.above = false});

  final Rect anchor;
  final Widget child;
  // Above the anchor first (the formatting toolbar).
  final bool above;

  @override
  Widget build(BuildContext context) => CustomSingleChildLayout(
    delegate: _AnchorLayout(anchor, above),
    child: Appear(child: child),
  );
}

class _AnchorLayout extends SingleChildLayoutDelegate {
  _AnchorLayout(this.anchor, this.above);

  final Rect anchor;
  final bool above;
  static const _gap = 6.0;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) => constraints.loosen();

  @override
  Offset getPositionForChild(Size size, Size child) {
    final x = anchor.left.clamp(
      Space.sm,
      (size.width - child.width - Space.sm).clamp(Space.sm, double.infinity),
    );
    final below = anchor.bottom + _gap;
    final over = anchor.top - _gap - child.height;
    final fitsBelow = below + child.height <= size.height - Space.sm;
    final fitsAbove = over >= Space.sm;
    final y = (above ? (fitsAbove || !fitsBelow) : !fitsBelow && fitsAbove) ? over : below;
    return Offset(x, y.clamp(0, (size.height - child.height).clamp(0, double.infinity)));
  }

  @override
  bool shouldRelayout(_AnchorLayout old) => old.anchor != anchor || old.above != above;
}

// Fades and grows in a little as it first shows; at once under reduced motion.
class Appear extends StatelessWidget {
  const Appear({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (Motion.reduced(context)) return child;
    return TweenAnimationBuilder<double>(
      tween: Tween(begin: 0, end: 1),
      duration: Motion.overlay,
      curve: Motion.curve,
      child: child,
      builder: (context, t, child) => Opacity(
        opacity: t,
        child: Transform.scale(
          scale: Motion.menuScale + (1 - Motion.menuScale) * t,
          alignment: Alignment.topLeft,
          child: child,
        ),
      ),
    );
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
        boxShadow: const [
          BoxShadow(color: Color(0x1F000000), blurRadius: 16, offset: Offset(0, 4)),
        ],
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

// Entries with one highlighted; the pointer highlights and picks too.
class MenuList extends StatelessWidget {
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
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final small = TextStyle(fontSize: Font.small, color: palette.faint);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (heading != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.sm, Space.xs, Space.sm, Space.xs),
            child: Text(heading!, style: small),
          ),
        if (entries.isEmpty)
          Padding(
            padding: const EdgeInsets.all(Space.sm),
            child: Text(empty, style: small),
          ),
        Flexible(
          child: ListView.builder(
            shrinkWrap: true,
            padding: EdgeInsets.zero,
            itemCount: entries.length,
            itemBuilder: (context, at) => _EntryRow(
              entry: entries[at],
              highlighted: at == index,
              onHover: () => onHighlight(at),
              onTap: () => onPick(at),
            ),
          ),
        ),
      ],
    );
  }
}

class _EntryRow extends StatelessWidget {
  const _EntryRow({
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
          padding: const EdgeInsets.fromLTRB(Space.sm, Space.sm, Space.sm, 2),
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
    if (!entry.enabled) {
      return Semantics(
        button: true,
        enabled: false,
        label: entry.label,
        excludeSemantics: true,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 6),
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
      );
    }
    final color = entry.danger ? palette.error : palette.text;
    return Semantics(
      button: true,
      selected: highlighted,
      checked: entry.checked ? true : null,
      label: entry.label,
      excludeSemantics: true,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => onHover(),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: onTap,
          child: AnimatedContainer(
            duration: Motion.colour,
            curve: Motion.curve,
            decoration: BoxDecoration(
              color: highlighted ? palette.hover : palette.hover.withAlpha(0),
              borderRadius: BorderRadius.circular(Space.radiusSm),
            ),
            padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 6),
            child: Row(
              children: [
                if (entry.icon != null) ...[
                  Icon(entry.icon, size: 16, color: entry.danger ? palette.error : palette.muted),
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
                if (entry.checked) Icon(Icons.check, size: 15, color: palette.accent),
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
  });

  final List<MenuEntry> entries;
  final VoidCallback onClose;
  final String? heading;
  final double width;

  @override
  State<KeyboardMenu> createState() => _KeyboardMenuState();
}

class _KeyboardMenuState extends State<KeyboardMenu> {
  // Headings and entries that can't apply are passed over.
  late var _index = widget.entries.isEmpty || widget.entries.first.pickable
      ? 0
      : nextPickable(widget.entries, 0, 1);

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
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Focus(
    autofocus: true,
    onKeyEvent: _key,
    child: MenuCard(
      width: widget.width,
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
  );
}
