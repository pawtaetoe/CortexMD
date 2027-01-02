// The phone's bottom bar (docs/03 §5), on the desk: four places, each an icon over its name,
// the open one's on a pill of paper, with New in the middle, at least 60 px tall above the gesture bar. Each place listens to
// whether it is the current one, so a switch rebuilds the two whose mark moved.
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../state/phone_nav.dart';
import '../../state/workspace.dart' show readOnlyVaultHint;
import '../kit/app_icons.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../kit/tokens.dart';

// The bar's parts: the least it takes, each icon's box, the icon, and the gap between them
// and the name. The box and icon grow with the reader's text size.
const bottomBarHeight = 60.0;
const _iconBoxHeight = 28.0;
const _iconSize = 22.0;
const _labelGap = Space.xxs;
// The name's line as a share of its size, with the bar's room above and below the lot.
const _labelLine = 1.25;
const _barPad = Space.xs;
// The pill round an icon (paper for the open place, ink for New), and New's icon.
const _pillWidth = 52.0;
const _pillIcon = 20.0;

// What sits either side of New; Settings and the Bin are on the Pages screen.
const _before = [Destination.pages, Destination.search];
const _after = [Destination.calendar, Destination.tasks];
const _newLabel = 'New';

// The bar's height: its least, or what the icon and name take at the reader's text size.
double _barHeight(BuildContext context) {
  final scaler = MediaQuery.textScalerOf(context);
  final content =
      scaler.scale(_iconBoxHeight) +
      _labelGap +
      scaler.scale(Font.small) * _labelLine +
      2 * _barPad;
  return content > bottomBarHeight ? content : bottomBarHeight;
}

IconData _icon(Destination place, bool current) => switch (place) {
  Destination.pages => current ? AppIcons.pagesCurrent : AppIcons.pages,
  Destination.search => AppIcons.search,
  Destination.calendar => current ? AppIcons.calendarCurrent : AppIcons.calendar,
  Destination.tasks => current ? AppIcons.tasksCurrent : AppIcons.tasks,
  Destination.settings => current ? AppIcons.settingsCurrent : AppIcons.settings,
};

class BottomNav extends StatelessWidget {
  const BottomNav({
    super.key,
    required this.nav,
    required this.onReselect,
    required this.onNew,
    required this.onReadOnly,
    required this.readOnly,
  });

  final PhoneNav nav;
  // Opens what can be made, from New.
  final ValueChanged<BuildContext> onNew;
  // Says why New is off, when pressed in a read-only vault.
  final VoidCallback onReadOnly;
  final ValueListenable<bool> readOnly;
  // A tap on the place already shown (Pages opens its list).
  final ValueChanged<Destination> onReselect;

  // The size at which every name fits whole in a place `width` wide, no larger than usual: one
  // for all, so they stay alike.
  static double _nameSize(BuildContext context, double width) {
    final painter = TextPainter(
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
      maxLines: 1,
    );
    final style = DefaultTextStyle.of(context).style
        .copyWith(fontSize: Font.small, fontWeight: FontWeight.w600);
    var widest = 0.0;
    for (final name in [
      for (final place in [..._before, ..._after]) place.label,
      _newLabel,
    ]) {
      painter
        ..text = TextSpan(text: name, style: style)
        ..layout();
      widest = math.max(widest, painter.width);
    }
    painter.dispose();
    return Font.small * math.min(1, (width - 2 * Space.xxs) / widest);
  }

  Widget _place(Destination place, double nameSize) => Expanded(
    child: ValueSelector<Destination, bool>(
      listenable: nav.current,
      // Settings opens from the Pages screen.
      select: (current) =>
          current == place || (place == Destination.pages && current == Destination.settings),
      builder: (context, current, _) => NavItem(
        place: place,
        nameSize: nameSize,
        current: current,
        onTap: () => nav.current.value == place ? onReselect(place) : nav.go(place),
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: 'Places',
      child: ColoredBox(
        color: palette.sidebar,
        child: SafeArea(
          top: false,
          child: SizedBox(
            height: _barHeight(context),
            child: LayoutBuilder(
              builder: (context, room) {
                final size = _nameSize(
                  context,
                  room.maxWidth / (_before.length + _after.length + 1),
                );
                return Row(
                  children: [
                    for (final place in _before) _place(place, size),
                    Expanded(
                      child: ValueListenableBuilder<bool>(
                        valueListenable: readOnly,
                        builder: (context, off, _) => NewButton(
                          nameSize: size,
                          readOnly: off,
                          onPressed: off ? (_) => onReadOnly() : onNew,
                        ),
                      ),
                    ),
                    for (final place in _after) _place(place, size),
                  ],
                );
              },
            ),
          ),
        ),
      ),
    );
  }
}

// One place; public so render-scope tests can count its builds.
class NavItem extends StatelessWidget {
  const NavItem({
    super.key,
    required this.place,
    required this.nameSize,
    required this.current,
    required this.onTap,
  });

  final Destination place;
  final double nameSize;
  final bool current;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Semantics(
    selected: current,
    // The paper pill shows the current place, so Pressable's own fill stays off.
    child: Pressable(
      onPressed: onTap,
      label: place.label,
      padding: EdgeInsets.zero,
      child: ExcludeSemantics(
        child: _Face(
          icon: _icon(place, current),
          label: place.label,
          labelSize: nameSize,
          current: current,
        ),
      ),
    ),
  );
}

// New: an action, not a place, so it is an ink pill among them. In a read-only vault it is faint
// with no fill, and stays pressable, so a press is answered rather than lost.
class NewButton extends StatelessWidget {
  const NewButton({
    super.key,
    required this.nameSize,
    required this.readOnly,
    required this.onPressed,
  });

  final double nameSize;
  final bool readOnly;
  final ValueChanged<BuildContext> onPressed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final scaler = MediaQuery.textScalerOf(context);
    final height = scaler.scale(_iconBoxHeight);
    return Semantics(
      hint: readOnly ? readOnlyVaultHint : null,
      child: Pressable(
        onPressed: () => onPressed(context),
        label: _newLabel,
        padding: EdgeInsets.zero,
        child: ExcludeSemantics(
          child: _Stacked(
            icon: Container(
              width: scaler.scale(_pillWidth),
              height: height,
              decoration: BoxDecoration(
                color: readOnly ? null : palette.accentFill,
                borderRadius: BorderRadius.circular(height / 2),
              ),
              child: Icon(
                AppIcons.edit,
                size: scaler.scale(_pillIcon),
                color: readOnly ? palette.faint : palette.onAccent,
              ),
            ),
            label: _newLabel,
            labelSize: nameSize,
            strong: !readOnly,
            colour: readOnly ? palette.faint : palette.text,
          ),
        ),
      ),
    );
  }
}

// An icon over its name, centred in the bar's height.
class _Stacked extends StatelessWidget {
  const _Stacked({
    required this.icon,
    required this.label,
    required this.labelSize,
    required this.strong,
    required this.colour,
  });

  final Widget icon;
  final String label;
  final double labelSize;
  final bool strong;
  final Color colour;

  @override
  Widget build(BuildContext context) => SizedBox.expand(
    child: Column(
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        icon,
        const SizedBox(height: _labelGap),
        Text(
          label,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
            fontSize: labelSize,
            fontWeight: strong ? FontWeight.w600 : FontWeight.w400,
            color: colour,
          ),
        ),
      ],
    ),
  );
}

class _Face extends StatelessWidget {
  const _Face({
    required this.icon,
    required this.label,
    required this.labelSize,
    required this.current,
  });

  final IconData icon;
  final String label;
  final double labelSize;
  final bool current;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final colour = current ? palette.accentText : palette.muted;
    final scaler = MediaQuery.textScalerOf(context);
    final height = scaler.scale(_iconBoxHeight);
    return _Stacked(
      // The size stays outside, so a larger text size is never animated.
      icon: SizedBox(
        width: scaler.scale(_pillWidth),
        height: height,
        child: AnimatedContainer(
          duration: Motion.switchFor(context),
          curve: Motion.curve,
          decoration: BoxDecoration(
            color: current ? palette.lifted : palette.lifted.withAlpha(0),
            borderRadius: BorderRadius.circular(height / 2),
            boxShadow: current ? Elevation.lift(palette) : null,
          ),
          child: Icon(icon, size: scaler.scale(_iconSize), color: colour),
        ),
      ),
      label: label,
      labelSize: labelSize,
      strong: current,
      colour: colour,
    );
  }
}
