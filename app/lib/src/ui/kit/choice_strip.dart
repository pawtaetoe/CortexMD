// A row of choices, one chosen (Appearance's theme and font, the Bin's side, the page menu's
// width and text size): the chosen one filled on a sunken strip.
import 'package:flutter/widgets.dart';

import 'motion.dart';
import 'pressable.dart';
import 'tokens.dart';

class ChoiceStrip<T> extends StatelessWidget {
  const ChoiceStrip({
    super.key,
    required this.label,
    required this.values,
    required this.nameOf,
    required this.chosen,
    required this.onChosen,
    this.spokenOf,
    this.compact = false,
    this.scrolls = false,
  });

  // What the choice is, for screen readers.
  final String label;
  final List<T> values;
  final String Function(T value) nameOf;
  final T chosen;
  final ValueChanged<T> onChosen;
  // What screen readers say for a choice whose name is short ("S"); its name otherwise.
  final String Function(T value)? spokenOf;
  // Tighter, for a strip inside a menu.
  final bool compact;
  // Scrolls sideways where the choices are wider than the room, the chosen one kept in view.
  final bool scrolls;

  static const _compactSide = Space.sm;

  // How wide a compact strip is whose names are `names` wide: each with its sides, then the
  // strip's own padding and border.
  static double compactWidth(Iterable<double> names) =>
      names.fold(2 * Space.xxs + 2, (sum, name) => sum + name + 2 * _compactSide);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final strip = Semantics(
      label: label,
      container: true,
      explicitChildNodes: true,
      child: Container(
        padding: const EdgeInsets.all(Space.xxs),
        decoration: BoxDecoration(
          color: palette.codeFill,
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: palette.border),
        ),
        // On to a second line where larger text leaves too little room.
        child: Wrap(
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            for (final value in values)
              Semantics(
                inMutuallyExclusiveGroup: true,
                checked: value == chosen,
                child: _Reveal(
                  active: scrolls && value == chosen,
                  child: Pressable(
                    onPressed: () => onChosen(value),
                    label: spokenOf?.call(value),
                    fill: value == chosen ? palette.selected : null,
                    hoverFill: value == chosen ? palette.selected : null,
                    padding: EdgeInsets.symmetric(
                      horizontal: compact ? _compactSide : Space.md,
                      vertical: compact ? 3 : 5,
                    ),
                    child: ExcludeSemantics(
                      excluding: spokenOf != null,
                      child: Text(
                        nameOf(value),
                        style: TextStyle(
                          fontSize: Font.uiFor(context),
                          fontWeight: value == chosen ? FontWeight.w600 : FontWeight.w400,
                          color: value == chosen ? palette.text : palette.muted,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
    return scrolls ? SingleChildScrollView(scrollDirection: Axis.horizontal, child: strip) : strip;
  }
}

// Scrolls the strip to bring its choice into view when it opens and when it becomes the chosen.
class _Reveal extends StatefulWidget {
  const _Reveal({required this.active, required this.child});

  final bool active;
  final Widget child;

  @override
  State<_Reveal> createState() => _RevealState();
}

class _RevealState extends State<_Reveal> {
  @override
  void initState() {
    super.initState();
    if (widget.active) _reveal(animate: false);
  }

  @override
  void didUpdateWidget(_Reveal oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.active && !oldWidget.active) _reveal(animate: true);
  }

  void _reveal({required bool animate}) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final scrollable = Scrollable.maybeOf(context);
      final box = context.findRenderObject();
      if (scrollable == null || box == null) return;
      scrollable.position.ensureVisible(
        box,
        duration: animate ? Motion.colourFor(context) : Duration.zero,
        curve: Motion.curve,
      );
    });
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
