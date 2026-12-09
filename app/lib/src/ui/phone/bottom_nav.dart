// The phone's bottom bar (docs/03 §5): five places, each an icon over its name, 56 px tall
// above the gesture bar, and the Capture button floating above it. Each item listens to
// whether it is the current one, so a switch rebuilds the two items whose mark moved.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../state/phone_nav.dart';
import '../../state/workspace.dart' show readOnlyVaultHint;
import '../motion.dart';
import '../selector.dart';
import '../tokens.dart';

const bottomBarHeight = 56.0;

IconData _icon(Destination place, bool current) => switch (place) {
  Destination.pages => current ? Icons.description : Icons.description_outlined,
  Destination.search => Icons.search,
  Destination.calendar => current ? Icons.calendar_month : Icons.calendar_month_outlined,
  Destination.tasks => current ? Icons.check_circle : Icons.check_circle_outline,
  Destination.settings => current ? Icons.settings : Icons.settings_outlined,
};

class BottomNav extends StatelessWidget {
  const BottomNav({super.key, required this.nav, required this.onReselect});

  final PhoneNav nav;
  // A tap on the place already shown (Pages opens its list).
  final ValueChanged<Destination> onReselect;

  Widget _place(Destination place) => Expanded(
    child: ValueSelector<Destination, bool>(
      listenable: nav.current,
      select: (current) => current == place,
      builder: (context, current, _) => NavItem(
        place: place,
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
            height: bottomBarHeight,
            child: Row(children: [for (final place in Destination.values) _place(place)]),
          ),
        ),
      ),
    );
  }
}

// One place; public so render-scope tests can count its builds.
class NavItem extends StatelessWidget {
  const NavItem({super.key, required this.place, required this.current, required this.onTap});

  final Destination place;
  final bool current;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Semantics(
    button: true,
    selected: current,
    label: place.label,
    excludeSemantics: true,
    child: InkResponse(
      onTap: onTap,
      containedInkWell: true,
      highlightShape: BoxShape.rectangle,
      child: _Face(icon: _icon(place, current), label: place.label, current: current),
    ),
  );
}

// Capture: an action, not a place, so it floats above the bar rather than sitting among the
// places. It shows on Pages, the Calendar and Tasks, fading in and out as they come and go.
const _capturePlaces = {Destination.pages, Destination.calendar, Destination.tasks};

class CaptureButton extends StatelessWidget {
  const CaptureButton({
    super.key,
    required this.nav,
    required this.onCapture,
    required this.readOnly,
  });

  final PhoneNav nav;
  // Opens the quick capture sheet; off while the vault is read-only.
  final VoidCallback onCapture;
  final ValueListenable<bool> readOnly;

  @override
  Widget build(BuildContext context) => ValueSelector<Destination, bool>(
    listenable: nav.current,
    select: _capturePlaces.contains,
    builder: (context, shown, _) => AnimatedSwitcher(
      duration: Motion.switchFor(context),
      switchInCurve: Motion.curve,
      switchOutCurve: Motion.curve,
      child: shown
          ? ValueListenableBuilder<bool>(
              key: const ValueKey('capture'),
              valueListenable: readOnly,
              builder: (context, readOnly, _) => _CaptureFace(onTap: readOnly ? null : onCapture),
            )
          : const SizedBox.shrink(),
    ),
  );
}

// Off, saying why, while the vault is read-only.
class _CaptureFace extends StatelessWidget {
  const _CaptureFace({required this.onTap});

  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      hint: onTap == null ? null : 'Add a line to today’s inbox page',
      child: FloatingActionButton(
        onPressed: onTap,
        heroTag: null,
        tooltip: onTap == null ? readOnlyVaultHint : 'Capture',
        backgroundColor: onTap == null ? palette.accentFill.withAlpha(115) : palette.accentFill,
        foregroundColor: palette.onAccent,
        elevation: 2,
        focusElevation: 2,
        hoverElevation: 2,
        highlightElevation: 2,
        disabledElevation: 0,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(Space.radiusLg)),
        child: const Icon(Icons.edit_note, size: 28),
      ),
    );
  }
}

class _Face extends StatelessWidget {
  const _Face({required this.icon, required this.label, required this.current});

  final IconData icon;
  final String label;
  final bool current;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final colour = current ? palette.accent : palette.muted;
    return Column(
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        // A soft pill marks the current place, besides its colour and filled icon.
        AnimatedContainer(
          duration: Motion.reduced(context) ? Duration.zero : Motion.colour,
          curve: Motion.curve,
          width: 52,
          height: 28,
          decoration: BoxDecoration(
            color: current ? palette.selected : palette.selected.withAlpha(0),
            borderRadius: BorderRadius.circular(14),
          ),
          child: Icon(icon, size: 22, color: colour),
        ),
        const SizedBox(height: 2),
        Text(
          label,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
            fontSize: Font.small,
            fontWeight: current ? FontWeight.w600 : FontWeight.w500,
            color: colour,
          ),
        ),
      ],
    );
  }
}
