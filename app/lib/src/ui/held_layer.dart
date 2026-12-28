// Asks before pages leave this device because the server no longer has them, one side at a
// time. Closed without an answer, the pages stay, and a notice asks again when pressed.
import 'package:flutter/material.dart';

import '../core/backend.dart';
import '../state/held_removals.dart';
import '../state/workspace.dart';
import 'confirm.dart';
import 'held_list.dart';
import 'kit/buttons.dart';
import 'page/conflict_notices.dart';

// Asks by itself as sync finds something new.
class HeldLayer extends StatefulWidget {
  const HeldLayer({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<HeldLayer> createState() => _HeldLayerState();
}

class _HeldLayerState extends State<HeldLayer> {
  // What each side was last asked about; null once the user put it off, so only the notice
  // asks again.
  final _asked = <String, HeldRemovals?>{};
  var _showing = false;

  ValueNotifier<List<HeldRemovals>> get _held => widget.workspace.vaultNotices.held;

  @override
  void initState() {
    super.initState();
    _held.addListener(_ask);
    WidgetsBinding.instance.addPostFrameCallback((_) => _ask());
  }

  @override
  void dispose() {
    _held.removeListener(_ask);
    super.dispose();
  }

  bool _isNew(HeldRemovals held) => switch (_asked[held.side]) {
    null => !_asked.containsKey(held.side),
    final asked => !asked.asksAs(held),
  };

  Future<void> _ask() async {
    if (_showing) return;
    _showing = true;
    while (mounted) {
      final sides = {for (final held in _held.value) held.side};
      _asked.removeWhere((side, _) => !sides.contains(side));
      final next = _held.value.where(_isNew).firstOrNull;
      if (next == null) break;
      _asked[next.side] = next;
      if (!await askAboutHeld(context, widget.workspace, next)) _asked[next.side] = null;
    }
    _showing = false;
  }

  @override
  Widget build(BuildContext context) => const SizedBox.shrink();
}

// Whether the user answered.
Future<bool> askAboutHeld(BuildContext context, Workspace workspace, HeldRemovals held) async {
  final place = _placeOf(workspace, held);
  final remove = await choose(
    context,
    title: held.title(place),
    body: held.body(place, guest: workspace.guest),
    details: HeldList(workspace: workspace, held: held),
    keep: 'Keep my pages',
    action: held.remove,
  );
  if (remove == null) return false;
  // Others wait by now, which the answer isn't about.
  final waiting = workspace.vaultNotices.held.value.where((each) => each.side == held.side);
  if (waiting.any((now) => !now.asksAs(held))) return true;
  try {
    await workspace.backend.answerRemovals(side: held.side, count: held.count, keep: !remove);
  } on Object catch (error) {
    workspace.notices.error(failureWords(error));
  }
  return true;
}

String _placeOf(Workspace workspace, HeldRemovals held) =>
    held.name ?? workspace.sidebar.section(held.side)?.name ?? held.side;

// What still waits for an answer, a notice each.
class HeldNotices extends StatelessWidget {
  const HeldNotices({super.key, required this.workspace, required this.margin});

  final Workspace workspace;
  final EdgeInsets margin;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<List<HeldRemovals>>(
    valueListenable: workspace.vaultNotices.held,
    builder: (context, waiting, _) => Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final held in waiting)
          NoticeBox(
            key: ValueKey(held.side),
            margin: margin,
            label: 'Pages waiting for your answer',
            words: held.summary(_placeOf(workspace, held)),
            actions: [
              LabelButton('Decide…', onPressed: () => askAboutHeld(context, workspace, held)),
            ],
          ),
      ],
    ),
  );
}
