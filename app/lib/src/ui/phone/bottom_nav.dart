// The phone's bottom bar (docs/03 §5): five places and Capture, each an icon over its name,
// 56 px tall above the gesture bar. Each item listens to whether it is the current one, so a
// switch rebuilds the two items whose mark moved.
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
  const BottomNav({
    super.key,
    required this.nav,
    required this.onReselect,
    required this.onCapture,
    required this.readOnly,
  });

  final PhoneNav nav;
  // A tap on the place already shown (Pages opens its list).
  final ValueChanged<Destination> onReselect;
  // Opens the quick capture sheet; off while the vault is read-only.
  final VoidCallback onCapture;
  final ValueListenable<bool> readOnly;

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
            child: Row(
              children: [
                _place(Destination.pages),
                _place(Destination.search),
                Expanded(
                  child: ValueListenableBuilder<bool>(
                    valueListenable: readOnly,
                    builder: (context, readOnly, _) =>
                        CaptureItem(onTap: readOnly ? null : onCapture),
                  ),
                ),
                for (final place in Destination.values.skip(2)) _place(place),
              ],
            ),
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

// Capture: an action, not a place, so it is never the current one. Off, saying why, while
// the vault is read-only.
class CaptureItem extends StatelessWidget {
  const CaptureItem({super.key, required this.onTap});

  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final face = Semantics(
      button: true,
      enabled: onTap != null,
      label: 'Capture',
      hint: onTap == null ? readOnlyVaultHint : 'Add a line to today’s inbox page',
      excludeSemantics: true,
      child: InkResponse(
        onTap: onTap,
        containedInkWell: true,
        highlightShape: BoxShape.rectangle,
        child: Opacity(
          opacity: onTap == null ? 0.45 : 1,
          child: const _Face(icon: Icons.add_box_outlined, label: 'Capture', current: false),
        ),
      ),
    );
    return onTap == null ? Tooltip(message: readOnlyVaultHint, child: face) : face;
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
