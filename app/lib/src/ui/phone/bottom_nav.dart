// The phone's bottom bar (docs/03 §5): five places, each an icon over its name, at least 56 px
// tall above the gesture bar, and the Capture button floating above it. Each item listens to
// whether it is the current one, so a switch rebuilds the two items whose mark moved.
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
const bottomBarHeight = 56.0;
const _iconBoxHeight = 28.0;
// The current place's ink bar.
const _currentBarHeight = 3.0;
const _iconSize = 22.0;
const _labelGap = Space.xxs;
// The name's line as a share of its size, with the bar's room above and below the lot.
const _labelLine = 1.25;
const _barPad = Space.xs;
// Capture's icon.
const _captureIcon = 28.0;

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
  const BottomNav({super.key, required this.nav, required this.onReselect});

  final PhoneNav nav;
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
    for (final place in Destination.values) {
      painter
        ..text = TextSpan(text: place.label, style: style)
        ..layout();
      widest = math.max(widest, painter.width);
    }
    painter.dispose();
    return Font.small * math.min(1, (width - 2 * Space.xxs) / widest);
  }

  Widget _place(Destination place, double nameSize) => Expanded(
    child: ValueSelector<Destination, bool>(
      listenable: nav.current,
      select: (current) => current == place,
      builder: (context, current, _) => NavItem(
        place: place,
        nameSize: nameSize,
        current: current,
        onTap: () => current ? onReselect(place) : nav.go(place),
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
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: palette.sidebar,
          border: Border(top: BorderSide(color: palette.border)),
        ),
        child: SafeArea(
          top: false,
          child: SizedBox(
            height: _barHeight(context),
            child: LayoutBuilder(
              builder: (context, room) {
                final size = _nameSize(context, room.maxWidth / Destination.values.length);
                return Row(children: [for (final place in Destination.values) _place(place, size)]);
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
    // The bar and weight show the current place, so Pressable's own fill stays off.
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

// Capture: an action, not a place, so it floats above the bar rather than sitting among the
// places. It shows on Pages, the Calendar and Tasks, fading in and out as they come and go,
// but not over an open History, whose rows it would cover.
const _capturePlaces = {Destination.pages, Destination.calendar, Destination.tasks};

class CaptureButton extends StatelessWidget {
  const CaptureButton({
    super.key,
    required this.nav,
    required this.history,
    required this.onCapture,
    required this.onReadOnly,
    required this.readOnly,
  });

  final PhoneNav nav;
  // The page whose History is open, or null.
  final ValueListenable<String?> history;
  // Opens the quick capture sheet.
  final VoidCallback onCapture;
  // Says why Capture is off, when pressed in a read-only vault.
  final VoidCallback onReadOnly;
  final ValueListenable<bool> readOnly;

  @override
  Widget build(BuildContext context) => ValueSelector<String?, bool>(
    listenable: history,
    select: (page) => page != null,
    builder: (context, covered, _) => ValueSelector<Destination, bool>(
      listenable: nav.current,
      select: _capturePlaces.contains,
      builder: (context, offered, _) => AnimatedSwitcher(
        duration: Motion.switchFor(context),
        switchInCurve: Motion.curve,
        switchOutCurve: Motion.curve,
        child: offered && !covered
            ? ValueListenableBuilder<bool>(
                key: const ValueKey('capture'),
                valueListenable: readOnly,
                builder: (context, readOnly, _) =>
                    _CaptureFace(readOnly: readOnly, onTap: readOnly ? onReadOnly : onCapture),
              )
            : const SizedBox.shrink(),
      ),
    ),
  );
}

// Faint with no fill, and saying why when pressed, while the vault is read-only. It stays pressable, so
// a press is answered rather than lost.
class _CaptureFace extends StatelessWidget {
  const _CaptureFace({required this.readOnly, required this.onTap});

  final bool readOnly;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      // The tooltip already names why it is off.
      hint: readOnly ? null : 'Add a line to today’s page',
      child: FloatingActionButton(
        onPressed: onTap,
        heroTag: null,
        tooltip: readOnly ? readOnlyVaultHint : 'Quick capture',
        // Off, it takes the bar's own colour: it floats over the page, so not see-through.
        backgroundColor: readOnly ? palette.raised : palette.accentFill,
        foregroundColor: readOnly ? palette.faint : palette.onAccent,
        elevation: readOnly ? 0 : 2,
        focusElevation: 2,
        hoverElevation: 2,
        highlightElevation: 2,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(Space.radiusLg),
          side: BorderSide(color: palette.border),
        ),
        child: const Icon(AppIcons.capture, size: _captureIcon),
      ),
    );
  }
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
    return Stack(
      fit: StackFit.expand,
      children: [
        Column(
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            SizedBox(
              height: scaler.scale(_iconBoxHeight),
              child: Icon(icon, size: scaler.scale(_iconSize), color: colour),
            ),
            const SizedBox(height: _labelGap),
            Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: labelSize,
                fontWeight: current ? FontWeight.w600 : FontWeight.w400,
                color: colour,
              ),
            ),
          ],
        ),
        // An ink bar over the current place.
        Positioned(
          top: 0,
          left: Space.tight,
          right: Space.tight,
          height: _currentBarHeight,
          child: AnimatedContainer(
            duration: Motion.reduced(context) ? Duration.zero : Motion.colour,
            curve: Motion.curve,
            color: current ? palette.accent : palette.accent.withAlpha(0),
          ),
        ),
      ],
    );
  }
}
