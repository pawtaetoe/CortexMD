// The sync mark beside the Server heading (docs/03 §4; the React app's SyncIndicator):
// turning arrows while syncing, an amber crossed cloud and "Offline" offline, an amber "!"
// when the user must act, a muted tick once synced. Its words are its tooltip and label; a
// press opens Settings, where the server is set up and paired. Nothing shows before a first
// sync, and an icon alone keeps one slot. Only it rebuilds when sync changes.
import 'package:flutter/material.dart';

import '../../state/sync_watch.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';

const _slot = 22.0;

class SyncMark extends StatelessWidget {
  const SyncMark({super.key, required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(minWidth: _slot, minHeight: _slot),
    child: ValueListenableBuilder<SyncView?>(
      valueListenable: workspace.sync.view,
      builder: (context, view, _) => AnimatedSwitcher(
        duration: Motion.colour,
        child: view == null
            ? const SizedBox.shrink()
            : SyncFace(
                key: ValueKey(view.look),
                view: view,
                onPressed: () => workspace.openSettings(view.fix),
              ),
      ),
    ),
  );
}

// What the mark says, in plain words.
String syncWords(BuildContext context, SyncView view) {
  final last = view.lastSynced;
  final words = MaterialLocalizations.of(context);
  final lastSynced = last == null
      ? 'Not synced yet'
      : () {
          final at = DateTime.fromMillisecondsSinceEpoch(last * 1000);
          return 'Last synced ${words.formatMediumDate(at)}, '
              '${words.formatTimeOfDay(TimeOfDay.fromDateTime(at))}';
        }();
  return switch (view.look) {
    SyncLook.syncing => 'Syncing…',
    SyncLook.attention => view.problem ?? 'Sync needs you',
    SyncLook.offline =>
      'Offline. Synced pages stay editable and sync when you’re back online. $lastSynced.',
    SyncLook.synced => lastSynced,
  };
}

// The mark itself; public so render-scope tests can count its rebuilds.
class SyncFace extends StatelessWidget {
  const SyncFace({super.key, required this.view, required this.onPressed});

  final SyncView view;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final words = syncWords(context, view);
    final colour = switch (view.look) {
      SyncLook.offline || SyncLook.attention => palette.warn,
      SyncLook.syncing || SyncLook.synced => palette.muted,
    };
    final icon = switch (view.look) {
      SyncLook.syncing => _Turning(child: Icon(AppIcons.syncing, size: 14, color: colour)),
      SyncLook.offline => Icon(AppIcons.offline, size: 14, color: colour),
      SyncLook.attention => Icon(AppIcons.error, size: 14, color: colour),
      SyncLook.synced => Icon(AppIcons.synced, size: 14, color: colour),
    };
    return Tooltip(
      message: words,
      excludeFromSemantics: true,
      child: Pressable(
        onPressed: onPressed,
        label: words,
        padding: const EdgeInsets.all(Space.xs),
        // Offline says so in words too.
        child: view.look != SyncLook.offline
            ? icon
            : Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  icon,
                  const SizedBox(width: Space.xs),
                  Flexible(
                    child: ExcludeSemantics(
                      child: Text(
                        'Offline',
                        style: TextStyle(fontSize: Font.small, color: palette.faint),
                      ),
                    ),
                  ),
                ],
              ),
      ),
    );
  }
}

// Turns once every 2 s, by transform only; still under reduced motion.
class _Turning extends StatefulWidget {
  const _Turning({required this.child});

  final Widget child;

  @override
  State<_Turning> createState() => _TurningState();
}

class _TurningState extends State<_Turning> with SingleTickerProviderStateMixin {
  late final _turns = AnimationController(vsync: this, duration: const Duration(seconds: 2));

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (Motion.reduced(context)) {
      _turns.stop();
    } else if (!_turns.isAnimating) {
      _turns.repeat();
    }
  }

  @override
  void dispose() {
    _turns.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => RotationTransition(turns: _turns, child: widget.child);
}
