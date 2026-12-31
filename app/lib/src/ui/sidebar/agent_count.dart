// A sidebar row's open agent threads (docs/design.md, Signature): the agent's mark with the
// count beside it, and nothing when there are none.
import 'package:flutter/material.dart';

import '../kit/hands.dart';
import '../kit/tokens.dart';

class AgentCount extends StatelessWidget {
  const AgentCount(this.count, {super.key});

  final int count;

  @override
  Widget build(BuildContext context) {
    if (count == 0) return const SizedBox.shrink();
    final words = count == 1 ? '1 open agent note' : '$count open agent notes';
    return Padding(
      padding: const EdgeInsets.only(left: Space.tight),
      child: Tooltip(
        message: words,
        excludeFromSemantics: true,
        child: Semantics(
          label: words,
          excludeSemantics: true,
          child: DefaultTextStyle.merge(
            style: const TextStyle(fontSize: Font.small),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                const AgentMark(),
                const SizedBox(width: Space.xs),
                Text(
                  '$count',
                  style: Palette.of(context)
                      .agentWords(Font.small)
                      .copyWith(fontWeight: FontWeight.w700),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
