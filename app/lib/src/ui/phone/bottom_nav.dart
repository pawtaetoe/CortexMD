// The phone's bottom bar (docs/03 §5): five places, each an icon over its name, 56 px tall
// above the gesture bar. Each item listens to whether it is the current one, so a switch
// rebuilds the two items whose mark moved.
import 'package:flutter/material.dart';

import '../../state/phone_nav.dart';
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
                for (final place in Destination.values)
                  Expanded(
                    child: ValueSelector<Destination, bool>(
                      listenable: nav.current,
                      select: (current) => current == place,
                      builder: (context, current, _) => NavItem(
                        place: place,
                        current: current,
                        onTap: () => current ? onReselect(place) : nav.go(place),
                      ),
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

// One place; public so render-scope tests can count its builds.
class NavItem extends StatelessWidget {
  const NavItem({super.key, required this.place, required this.current, required this.onTap});

  final Destination place;
  final bool current;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final colour = current ? palette.accent : palette.muted;
    return Semantics(
      button: true,
      selected: current,
      label: place.label,
      excludeSemantics: true,
      child: InkResponse(
        onTap: onTap,
        containedInkWell: true,
        highlightShape: BoxShape.rectangle,
        child: Column(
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
              child: Icon(_icon(place, current), size: 22, color: colour),
            ),
            const SizedBox(height: 2),
            Text(
              place.label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: Font.small,
                fontWeight: current ? FontWeight.w600 : FontWeight.w500,
                color: colour,
              ),
            ),
          ],
        ),
      ),
    );
  }
}
