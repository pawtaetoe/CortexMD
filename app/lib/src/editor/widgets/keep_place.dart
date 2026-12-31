// The reader's place on the page while something above it changes height, or another version of
// the page takes its rows' place. Corrected as the list is laid out, so no frame shows the page
// moved, and a drag or fling goes on from the new place.
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

// `box` is about to change size: if it is above the visible page, the lines on screen stay put.
void keepPlace(BuildContext context, RenderBox? box) {
  final place = context.findAncestorRenderObjectOfType<_RenderPlace>();
  if (place == null || box == null || !box.hasSize) return;
  final bottom = box.localToGlobal(Offset(0, box.size.height), ancestor: place.parent);
  if (bottom.dy <= 0) place.hold();
}

// A list whose lines on screen stay put when `generation` changes, or `beside`: whether a panel
// takes room from the lines, which wraps them again. `moved` tells where an item of the last
// generation stands in this one, null when it is gone.
class KeptPlaceList extends ListView {
  const KeptPlaceList.custom({
    super.key,
    super.controller,
    required EdgeInsets super.padding,
    required super.childrenDelegate,
    required this.generation,
    required this.beside,
    required this.moved,
  }) : super.custom();

  final int generation;
  final bool beside;
  final int? Function(int item) moved;

  @override
  List<Widget> buildSlivers(BuildContext context) => [
    _Place(
      generation: generation,
      beside: beside,
      moved: moved,
      child: super.buildSlivers(context).single,
    ),
  ];
}

class _Place extends SingleChildRenderObjectWidget {
  const _Place({
    required this.generation,
    required this.beside,
    required this.moved,
    required super.child,
  });

  final int generation;
  final bool beside;
  final int? Function(int item) moved;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderPlace(generation, beside);

  @override
  void updateRenderObject(BuildContext context, _RenderPlace renderObject) => renderObject
    ..besidePanel(beside)
    ..regenerate(generation, moved);
}

class _RenderPlace extends RenderProxySliver {
  _RenderPlace(this._generation, this._beside);

  int _generation;
  bool _beside;
  int? Function(int item)? _moved;
  // The items on screen before the change, the best to hold first; null when none is held.
  List<({int item, double offset})>? _seen;
  // Where the page was scrolled to as the changed rows were first laid out.
  double? _from;
  var _placed = false;

  RenderSliverEdgeInsetsPadding get _padding => child! as RenderSliverEdgeInsetsPadding;

  RenderSliverMultiBoxAdaptor get _list => _padding.child! as RenderSliverMultiBoxAdaptor;

  // Each built item's place in the page's content.
  Iterable<({int item, double offset})> get _items sync* {
    final list = _list;
    for (var row = list.firstChild; row != null; row = list.childAfter(row)) {
      final offset = list.childScrollOffset(row);
      if (offset != null) yield (item: list.indexOf(row), offset: _padding.beforePadding + offset);
    }
  }

  void besidePanel(bool beside) {
    if (beside == _beside) return;
    _beside = beside;
    hold();
  }

  void regenerate(int generation, int? Function(int item) moved) {
    if (generation == _generation) return;
    _generation = generation;
    hold();
    _moved = moved;
  }

  // Holds the lines on screen where they are through the next layout. At the page's top there
  // is nothing above to hold them against.
  void hold() {
    if (_seen != null || geometry == null) return;
    final top = (parent! as RenderViewportBase).offset.pixels;
    if (top <= 0) return;
    final middle = top + constraints.viewportMainAxisExtent / 2;
    final bottom = top + constraints.viewportMainAxisExtent;
    final items = _items.toList();
    _seen = [
      ...items.where((each) => each.offset >= top && each.offset < middle),
      // A line cut by the top edge that fills half the screen is the one being read.
      ...items.where((each) => each.offset < top).toList().reversed.take(1),
      ...items.where((each) => each.offset >= middle && each.offset < bottom),
    ];
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _seen = null;
      _moved = null;
      _from = null;
      _placed = false;
    });
  }

  @override
  void performLayout() {
    super.performLayout();
    final seen = _seen;
    if (seen == null) return;
    final from = _from ??= constraints.scrollOffset;
    if (geometry!.scrollOffsetCorrection != null) return;
    if (_placed) {
      // The page may now end above where the held line would put the screen.
      final most = math.max(0.0, geometry!.scrollExtent - constraints.viewportMainAxisExtent);
      _scrollBy(math.min(0, most - constraints.scrollOffset));
      return;
    }
    for (final (:item, :offset) in seen) {
      final to = _moved == null ? item : _moved!(item);
      if (to == null) continue;
      final now = _offsetOf(to);
      // The list moved its rows itself; it is laid out again first.
      if (geometry!.scrollOffsetCorrection != null) return;
      if (now == null) continue;
      _placed = true;
      final by = (now - constraints.scrollOffset) - (offset - from);
      _scrollBy(math.max(by, -constraints.scrollOffset));
      return;
    }
  }

  void _scrollBy(double by) {
    if (by.abs() < precisionErrorTolerance) {
      _layOut(constraints);
    } else {
      geometry = SliverGeometry(scrollOffsetCorrection: by);
    }
  }

  void _layOut(SliverConstraints within) {
    child!.layout(within, parentUsesSize: true);
    geometry = child!.geometry;
  }

  // Lines put in or taken out above can leave `item` unbuilt, so rows further and further off
  // are laid out until it is.
  double? _offsetOf(int item) {
    for (var reach = constraints.viewportMainAxisExtent; ; reach *= 2) {
      for (final each in _items) {
        if (each.item == item) return each.offset;
      }
      if (reach > _furthest) return null;
      _layOut(
        constraints.copyWith(
          cacheOrigin: -math.min(constraints.scrollOffset, reach),
          remainingCacheExtent: constraints.remainingCacheExtent + 2 * reach,
        ),
      );
      if (geometry!.scrollOffsetCorrection != null) return null;
    }
  }
}

// Further than any page is long.
const _furthest = 1e8;
