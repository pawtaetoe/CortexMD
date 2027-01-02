// A row of choices, one chosen (Appearance's theme and font, the Bin's side, the page menu's
// width and text size): the chosen one a sheet of paper on the strip, which slides to the next.
import 'dart:math';

import 'package:flutter/physics.dart';
import 'package:flutter/widgets.dart';

import 'motion.dart';
import 'pressable.dart';
import 'tokens.dart';

class ChoiceStrip<T> extends StatefulWidget {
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
    this.fills = false,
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
  // Takes the whole width, shared out evenly round the names, where they fit on one line.
  final bool fills;

  static const _pad = 3.0;
  static const _compactSide = Space.sm;

  // How wide a compact strip is whose names are `names` wide: each with its sides, then the
  // strip's own padding.
  static double compactWidth(Iterable<double> names) =>
      names.fold(2 * _pad, (sum, name) => sum + name + 2 * _compactSide);

  double get _side => compact ? _compactSide : Space.md;

  // How wide each choice is with its name on one line, as bold as when chosen.
  Map<T, double> _cellWidths(BuildContext context) {
    final style = DefaultTextStyle.of(context).style.merge(_nameStyle(context, chosen: true));
    final widths = <T, double>{};
    for (final value in values) {
      final name = TextPainter(
        text: TextSpan(text: nameOf(value), style: style),
        textScaler: MediaQuery.textScalerOf(context),
        textDirection: Directionality.of(context),
        maxLines: 1,
      )..layout();
      widths[value] = name.width.ceilToDouble() + 2 * _side;
      name.dispose();
    }
    return widths;
  }

  // The least width that keeps the names on one line.
  double leastWidth(BuildContext context) =>
      _cellWidths(context).values.fold(2 * _pad, (sum, width) => sum + width);

  static TextStyle _nameStyle(BuildContext context, {required bool chosen}) {
    final palette = Palette.of(context);
    return TextStyle(
      fontSize: Font.uiFor(context),
      fontWeight: chosen ? FontWeight.w600 : FontWeight.w400,
      color: chosen ? palette.text : palette.muted,
    );
  }

  @override
  State<ChoiceStrip<T>> createState() => _ChoiceStripState<T>();
}

class _ChoiceStripState<T> extends State<ChoiceStrip<T>> with SingleTickerProviderStateMixin {
  late final _slide = AnimationController.unbounded(vsync: this, value: 1);
  final _choices = GlobalKey();
  final _cells = <T, GlobalKey>{};
  // Where the sheet set off from; null when it lies on the chosen one.
  Rect? _from;

  @override
  void didUpdateWidget(ChoiceStrip<T> old) {
    super.didUpdateWidget(old);
    if (old.chosen == widget.chosen) return;
    _from = _sheetAt(old.chosen);
    if (_from == null || Motion.reduced(context)) {
      _slide.value = 1;
      return;
    }
    _slide
      ..value = 0
      ..animateWith(SpringSimulation(Motion.spring, 0, 1, 0, snapToEnd: true));
  }

  @override
  void dispose() {
    _slide.dispose();
    super.dispose();
  }

  Rect? _cellOf(T value) {
    final strip = _choices.currentContext?.findRenderObject();
    final cell = _cells[value]?.currentContext?.findRenderObject();
    if (strip is! RenderBox || cell is! RenderBox || !cell.hasSize) return null;
    return cell.localToGlobal(Offset.zero, ancestor: strip) & cell.size;
  }

  // The sheet on its way to `value`, or on it.
  Rect? _sheetAt(T value) {
    final to = _cellOf(value);
    return to == null || _from == null ? to : Rect.lerp(_from, to, _slide.value);
  }

  // How wide each choice is to fill `room`; null where the names need more than one line.
  Map<T, double>? _filling(BuildContext context, double room) {
    final widths = widget._cellWidths(context);
    final used = widths.values.fold(2 * ChoiceStrip._pad, (sum, width) => sum + width);
    if (room < used) return null;
    // A hair less than all of it, so rounding never pushes the last choice to a second line.
    final spare = max(0.0, (room - used) / widths.length - 0.01);
    return widths.map((value, width) => MapEntry(value, width + spare));
  }

  @override
  Widget build(BuildContext context) => widget.fills
      ? LayoutBuilder(builder: (context, box) => _strip(context, _filling(context, box.maxWidth)))
      : _strip(context, null);

  // With `widths`, each choice is as wide as that, its name in the middle.
  Widget _strip(BuildContext context, Map<T, double>? widths) {
    final palette = Palette.of(context);
    final spokenOf = widget.spokenOf;
    final strip = Semantics(
      label: widget.label,
      container: true,
      explicitChildNodes: true,
      child: Container(
        padding: const EdgeInsets.all(ChoiceStrip._pad),
        decoration: BoxDecoration(
          color: palette.chip,
          borderRadius: BorderRadius.circular(Space.radiusCard),
        ),
        child: CustomPaint(
          key: _choices,
          painter: _SheetPainter(_slide, palette, () => _sheetAt(widget.chosen)),
          // On to a second line where larger text leaves too little room.
          child: Wrap(
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              for (final value in widget.values)
                Semantics(
                  key: _cells.putIfAbsent(value, GlobalKey.new),
                  inMutuallyExclusiveGroup: true,
                  checked: value == widget.chosen,
                  child: _Reveal(
                    active: widget.scrolls && value == widget.chosen,
                    child: Pressable(
                      onPressed: () => widget.onChosen(value),
                      label: spokenOf?.call(value),
                      hoverFill: value == widget.chosen ? Palette.clear : null,
                      padding: EdgeInsets.symmetric(
                        horizontal: widths == null ? widget._side : 0,
                        vertical: widget.compact ? 3 : 5,
                      ),
                      child: ExcludeSemantics(
                        excluding: spokenOf != null,
                        child: SizedBox(
                          width: widths?[value],
                          child: Text(
                            widget.nameOf(value),
                            textAlign: widths == null ? null : TextAlign.center,
                            style: ChoiceStrip._nameStyle(context, chosen: value == widget.chosen),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
    return widget.scrolls
        ? SingleChildScrollView(scrollDirection: Axis.horizontal, child: strip)
        : strip;
  }
}

// The sheet under the chosen one's words. It reads the cells' places as it paints, so a larger
// text size or a second line moves it too.
class _SheetPainter extends CustomPainter {
  _SheetPainter(Listenable slide, this.palette, this.sheet) : super(repaint: slide);

  final Palette palette;
  final Rect? Function() sheet;

  @override
  void paint(Canvas canvas, Size size) {
    final rect = sheet();
    if (rect == null) return;
    BoxDecoration(
      color: palette.lifted,
      borderRadius: BorderRadius.circular(Space.radius),
      boxShadow: Elevation.lift(palette),
    ).createBoxPainter().paint(canvas, rect.topLeft, ImageConfiguration(size: rect.size));
  }

  @override
  bool shouldRepaint(_SheetPainter old) => true;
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
