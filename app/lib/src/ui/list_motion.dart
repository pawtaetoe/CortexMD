// FLIP moves for keyed items in lists (docs/03 §4): after each change a `ListMotion` says
// which items moved and from how far, and which are new to their list; a `MotionItem` then
// slides or fades in once. Items built later, as a list scrolls, just show.
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import 'flip.dart';

// Where an item showed before the change.
@immutable
class ItemMove {
  const ItemMove({required this.was, required this.now, required this.dy});

  // Its index in its list before and after; `was` is -1 when it is new to the list.
  final int was;
  final int now;
  // How far above where it is now it showed, in pixels, down a vertical list.
  final double dy;

  bool get fresh => was < 0;
}

class ListMotion {
  // `extentOf` gives an item's height when it is known; without it, items are measured.
  ListMotion({this.extentOf});

  final double Function(String id)? extentOf;
  // Bumped once per change, so a slide plays once, not on every rebuild.
  var generation = 0;
  var _settling = false;
  Map<String, List<String>>? _lists;
  final _moves = <(String, String), ItemMove>{};
  final _measured = <String, double>{};

  bool get measures => extentOf == null;

  void measure(String id, double height) => _measured[id] = height;

  // The move of `id` in `list` from the last change, while that change's frame is building.
  ItemMove? of(String list, String id) => _moves[(list, id)];

  // Takes the ids of each list as they show now, from a build. The first showing moves
  // nothing; a list left as it was costs one comparison.
  void update(Map<String, List<String>> next) {
    final before = _lists;
    _lists = next;
    if (before == null) return;
    final average = measures && _measured.isNotEmpty
        ? _measured.values.reduce((a, b) => a + b) / _measured.length
        : 0.0;
    final moves = <(String, String), ItemMove>{};
    for (final MapEntry(key: list, value: ids) in next.entries) {
      final was = before[list] ?? const <String>[];
      if (!identical(was, ids) && !listEquals(was, ids)) _diff(list, was, ids, average, moves);
    }
    if (moves.isEmpty) return;
    _moves
      ..clear()
      ..addAll(moves);
    generation++;
    if (_settling) return;
    _settling = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _settling = false;
      _moves.clear();
    });
  }

  void _diff(
    String list,
    List<String> was,
    List<String> now,
    double average,
    Map<(String, String), ItemMove> moves,
  ) {
    double extent(String id) => extentOf?.call(id) ?? _measured[id] ?? average;
    final tops = <String, (int, double)>{};
    var top = 0.0;
    for (final (at, id) in was.indexed) {
      tops[id] = (at, top);
      top += extent(id);
    }
    top = 0;
    for (final (at, id) in now.indexed) {
      final old = tops[id];
      if (old == null) {
        moves[(list, id)] = ItemMove(was: -1, now: at, dy: 0);
      } else if (old.$1 != at) {
        moves[(list, id)] = ItemMove(was: old.$1, now: at, dy: old.$2 - top);
      }
      top += extent(id);
    }
  }
}

Offset _down(ItemMove move) => Offset(0, move.dy);

// An item of a `ListMotion`'s list: slides from where it showed, or fades in when new to
// the list. Keyed by its owner with the item's own key.
class MotionItem extends StatefulWidget {
  const MotionItem({
    super.key,
    required this.motion,
    required this.list,
    required this.id,
    required this.child,
    this.offsetOf = _down,
  });

  final ListMotion motion;
  final String list;
  final String id;
  // Where a move starts from; down the list unless the list is a grid.
  final Offset Function(ItemMove move) offsetOf;
  final Widget child;

  @override
  State<MotionItem> createState() => _MotionItemState();
}

class _MotionItemState extends State<MotionItem> {
  late int _generation;

  @override
  void initState() {
    super.initState();
    _generation = widget.motion.generation;
    _measure();
  }

  @override
  void didUpdateWidget(MotionItem old) {
    super.didUpdateWidget(old);
    if (_generation == widget.motion.generation) return;
    _generation = widget.motion.generation;
    _measure();
  }

  // Its height as the next change finds it, taken once the frame has laid it out.
  void _measure() {
    if (!widget.motion.measures) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final box = context.findRenderObject();
      if (box is RenderBox && box.hasSize) widget.motion.measure(widget.id, box.size.height);
    });
  }

  @override
  Widget build(BuildContext context) {
    final move = widget.motion.of(widget.list, widget.id);
    return FlipSlide(
      generation: widget.motion.generation,
      from: move == null || move.fresh ? Offset.zero : widget.offsetOf(move),
      fadeIn: move?.fresh ?? false,
      child: widget.child,
    );
  }
}
