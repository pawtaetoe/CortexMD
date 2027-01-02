part of 'table_block.dart';

// A + bar along the table's bottom (rows) or right side (columns): a tap adds one; a drag
// adds one per row or column passed, and dragging back takes away only the ones this drag
// added, while they are still empty. Public so tests can find it.
class AddLinesBar extends StatefulWidget {
  const AddLinesBar({
    super.key,
    required this.label,
    required this.vertical,
    required this.shown,
    required this.step,
    required this.onAdd,
    required this.onTakeBack,
  });

  final String label;
  // A column bar stands upright and is dragged sideways.
  final bool vertical;
  // Whether the pointer is over the table.
  final bool shown;
  // How far a drag goes for each line: the last row's height or column's width.
  final double Function() step;
  final void Function(int count) onAdd;
  // Takes back up to `count` lines, saying how many it took.
  final int Function(int count) onTakeBack;

  @override
  State<AddLinesBar> createState() => _AddLinesBarState();
}

// The least a drag goes for each line.
const _leastStep = 24.0;
// A + bar's slim face, and the room along the table it takes with the hit area around it.
const _barThickness = 18.0;

double _barLane(BuildContext context) => math.max(_barThickness, minHit(context));

class _AddLinesBarState extends State<AddLinesBar> {
  var _dragging = false;
  var _focused = false;
  var _travel = 0.0;
  var _step = _leastStep;
  var _added = 0;

  void _start(DragStartDetails _) => setState(() {
    _dragging = true;
    _travel = 0;
    _added = 0;
    _step = widget.step().clamp(_leastStep, double.infinity);
  });

  void _move(DragUpdateDetails details) {
    _travel += details.primaryDelta ?? 0;
    final wanted = (_travel / _step).round().clamp(0, 1 << 20);
    if (wanted > _added) {
      widget.onAdd(wanted - _added);
      _added = wanted;
    } else if (wanted < _added) {
      _added -= widget.onTakeBack(_added - wanted);
    }
  }

  void _end([Object? _]) => setState(() => _dragging = false);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final vertical = widget.vertical;
    // A touch screen has no pointer to show it by; the keyboard shows it by focus.
    final shown = widget.shown || _dragging || _focused || isTouch(context);
    final duration = Motion.colourFor(context);
    // The drag stays on this detector; the tap, the focus and the name are the button's.
    return IgnorePointer(
      ignoring: !shown,
      child: AnimatedOpacity(
        opacity: shown ? 1 : 0,
        duration: duration,
        alwaysIncludeSemantics: true,
        child: Focus(
          canRequestFocus: false,
          skipTraversal: true,
          onFocusChange: (focused) => setState(() => _focused = focused),
          child: GestureDetector(
            onVerticalDragStart: vertical ? null : _start,
            onVerticalDragUpdate: vertical ? null : _move,
            onVerticalDragEnd: vertical ? null : _end,
            onVerticalDragCancel: vertical ? null : _end,
            onHorizontalDragStart: vertical ? _start : null,
            onHorizontalDragUpdate: vertical ? _move : null,
            onHorizontalDragEnd: vertical ? _end : null,
            onHorizontalDragCancel: vertical ? _end : null,
            child: Pressable(
              onPressed: () => widget.onAdd(1),
              label: widget.label,
              padding: EdgeInsets.zero,
              // The bar's face stays slim; the button around it is a finger wide on touch.
              child: Center(
                child: SizedBox(
                  width: vertical ? _barThickness : double.infinity,
                  height: vertical ? double.infinity : _barThickness,
                  child: AnimatedContainer(
                    duration: duration,
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      color: _dragging ? palette.selected : palette.codeFill,
                      borderRadius: BorderRadius.circular(Space.radius),
                    ),
                    child: Icon(AppIcons.add, size: 14, color: palette.muted),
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

// How far an arrow key moves a column's border.
const _nudgeStep = 16.0;

// A column's right border, lit under the pointer, in focus and while dragged. Arrow keys move
// it, as a drag does.
class _ColumnEdge extends StatefulWidget {
  const _ColumnEdge({required this.onStart, required this.onDrag, required this.onEnd});

  final VoidCallback onStart;
  final ValueChanged<double> onDrag;
  final VoidCallback onEnd;

  @override
  State<_ColumnEdge> createState() => _ColumnEdgeState();
}

class _ColumnEdgeState extends State<_ColumnEdge> {
  var _lit = false;
  var _focused = false;
  var _dragging = false;

  // A keyboard or screen-reader nudge is a whole drag of `delta`.
  void _nudge(double delta) {
    widget.onStart();
    widget.onDrag(delta);
    widget.onEnd();
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowLeft:
        _nudge(-_nudgeStep);
      case LogicalKeyboardKey.arrowRight:
        _nudge(_nudgeStep);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: 'Column width',
      hint: 'Left and right arrows change it',
      focusable: true,
      onIncrease: () => _nudge(_nudgeStep),
      onDecrease: () => _nudge(-_nudgeStep),
      child: Focus(
        onFocusChange: (focused) => setState(() => _focused = focused),
        onKeyEvent: _key,
        child: MouseRegion(
          cursor: SystemMouseCursors.resizeColumn,
          onEnter: (_) => setState(() => _lit = true),
          onExit: (_) => setState(() => _lit = false),
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onHorizontalDragStart: (_) {
              setState(() => _dragging = true);
              widget.onStart();
            },
            onHorizontalDragUpdate: (details) => widget.onDrag(details.primaryDelta ?? 0),
            onHorizontalDragEnd: (_) {
              setState(() => _dragging = false);
              widget.onEnd();
            },
            child: Center(
              child: AnimatedContainer(
                duration: Motion.colourFor(context),
                width: 2,
                color: _lit || _focused || _dragging ? palette.accent : palette.accent.withAlpha(0),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
