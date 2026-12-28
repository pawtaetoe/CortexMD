// A part of the window that Tab goes through whole before it goes on to the next, in reading
// order, each control it reaches scrolled into view.
import 'package:flutter/widgets.dart';

class FocusArea extends StatelessWidget {
  const FocusArea({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => FocusTraversalGroup(policy: _policy, child: child);
}

final _policy = _AreaPolicy();

class _AreaPolicy extends ReadingOrderTraversalPolicy {
  _AreaPolicy() : super(requestFocusCallback: focusInSight);

  FocusNode? first(List<FocusNode> nodes) =>
      nodes.isEmpty ? null : sortDescendants(nodes, nodes.first).first;
}

// The first of `nodes` in reading order.
FocusNode? firstInArea(List<FocusNode> nodes) => _policy.first(nodes);

// Flutter scrolls only the way Tab goes, so a control past the other edge would stay unseen.
void focusInSight(
  FocusNode node, {
  ScrollPositionAlignmentPolicy? alignmentPolicy,
  double? alignment,
  Duration? duration,
  Curve? curve,
}) {
  node.requestFocus();
  final target = node.context;
  if (target == null) return;
  for (final edge in const [
    ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
    ScrollPositionAlignmentPolicy.keepVisibleAtStart,
  ]) {
    Scrollable.ensureVisible(target, alignmentPolicy: edge);
  }
}
