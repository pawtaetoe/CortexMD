// The reader's place on the page while something above it, still built, changes height.
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

// Told once a frame, however many changes a box has in it.
final _changing = <RenderBox>{};

// `box` is about to change size: if it is above the visible page, the page scrolls by the
// difference, so the reader's place stays put.
void keepPlace(BuildContext context, RenderBox? box) {
  final scrollable = Scrollable.maybeOf(context);
  final page = scrollable?.context.findRenderObject();
  if (box == null || !box.hasSize || page == null) return;
  final before = box.size.height;
  if (box.localToGlobal(Offset(0, before), ancestor: page).dy > 0) return;
  if (!_changing.add(box)) return;
  SchedulerBinding.instance.addPostFrameCallback((_) {
    _changing.remove(box);
    // A row that shrank may have left the list since; its size is still the new one.
    if (!scrollable!.mounted) return;
    final position = scrollable.position;
    final to = position.pixels + box.size.height - before;
    if (to != position.pixels) position.jumpTo(to);
  });
}
