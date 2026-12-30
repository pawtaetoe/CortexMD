// What the read-only lock shows in GitHub's views (github-lock plan): a slim bar at the top
// to unlock for 30 minutes or lock again, and write controls that are off, with the reason,
// while their repository is read-only. App-core refuses those writes anyway.
import 'dart:async';

import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github.dart';
import '../../state/repo_locks.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/motion.dart';
import '../kit/tokens.dart';

const readOnlyTip = 'Read only. Unlock it to make changes.';

// Rebuilds `builder` with whether `repo` takes writes now; a null `repo` never does.
class WhenEditable extends StatelessWidget {
  const WhenEditable({
    super.key,
    required this.workspace,
    required this.repo,
    required this.builder,
  });

  final Workspace workspace;
  final String? repo;
  final Widget Function(BuildContext context, bool editable) builder;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: workspace.repoLocks.states,
    builder: (context, _, _) {
      final repo = this.repo;
      return builder(context, repo != null && workspace.repoLocks.editable(repo));
    },
  );
}

// `child` as is while `editable`; else with the read-only reason on hover and long-press.
Widget lockedTip({required bool editable, required Widget child}) =>
    editable ? child : Tooltip(message: readOnlyTip, child: child);

// A labelled write button, off with the reason while `repo` is read-only.
class LockedButton extends StatelessWidget {
  const LockedButton(
    this.label, {
    super.key,
    required this.workspace,
    required this.repo,
    required this.onPressed,
    this.tone = ButtonTone.quiet,
    this.busy = false,
  });

  final String label;
  final Workspace workspace;
  final String? repo;
  final VoidCallback? onPressed;
  final ButtonTone tone;
  final bool busy;

  @override
  Widget build(BuildContext context) => WhenEditable(
    workspace: workspace,
    repo: repo,
    builder: (context, editable) => lockedTip(
      editable: editable,
      child: LabelButton(
        label,
        tone: tone,
        busy: busy,
        spoken: editable ? null : '$label, read only',
        onPressed: editable ? onPressed : null,
      ),
    ),
  );
}

// The slim bar over a GitHub view of `repos`: "Read only · Unlock for 30 min" while any is
// read-only, "Editable for 29 min · Lock now" while all of those are unlocked, and nothing
// for repositories that are always editable. Its words crossfade; it keeps its height.
class LockBar extends StatefulWidget {
  const LockBar({super.key, required this.workspace, required this.repos});

  final Workspace workspace;
  final List<String> repos;

  @override
  State<LockBar> createState() => _LockBarState();
}

class _LockBarState extends State<LockBar> {
  // Brings the minutes left up to date while an unlock runs.
  Timer? _minute;
  var _busy = false;

  RepoLocks get _locks => widget.workspace.repoLocks;

  @override
  void initState() {
    super.initState();
    for (final repo in widget.repos) {
      _locks.watch(repo);
    }
  }

  @override
  void dispose() {
    _minute?.cancel();
    super.dispose();
  }

  void _tickWhile(bool unlocked) {
    if (!unlocked) {
      _minute?.cancel();
      _minute = null;
    } else {
      _minute ??= Timer.periodic(const Duration(minutes: 1), (_) => setState(() {}));
    }
  }

  Future<void> _run(List<String> repos, Future<void> Function(String repo) act) async {
    setState(() => _busy = true);
    try {
      for (final repo in repos) {
        await act(repo);
      }
    } on Object catch (error) {
      widget.workspace.notices.error('Couldn’t change the lock. ${failureWords(error)}');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: _locks.states,
    builder: (context, _, _) {
      final states = [for (final repo in widget.repos) _locks.of(repo)].nonNulls;
      final locked = [
        for (final state in states)
          if (state.reason == 'locked') state.repo,
      ];
      final unlocked = [
        for (final state in states)
          if (state.reason == 'unlocked') state,
      ];
      _tickWhile(locked.isEmpty && unlocked.isNotEmpty);
      final Widget shown;
      if (locked.isNotEmpty) {
        shown = _Bar(
          key: const ValueKey('locked'),
          icon: AppIcons.locked,
          words: widget.repos.length > 1 ? 'Read only: ${locked.join(', ')}' : 'Read only',
          action: 'Unlock for 30 min',
          busy: _busy,
          onPressed: () => _run(locked, _locks.unlock),
        );
      } else if (unlocked.isNotEmpty) {
        final until = unlocked
            .map((state) => state.unlockedUntil ?? 0)
            .reduce((a, b) => a < b ? a : b);
        shown = _Bar(
          key: const ValueKey('unlocked'),
          icon: AppIcons.unlocked,
          words: 'Editable for ${unlockLeftWords(until, DateTime.now())}',
          action: 'Lock now',
          busy: _busy,
          onPressed: () => _run([for (final state in unlocked) state.repo], _locks.lock),
        );
      } else {
        shown = const SizedBox(key: ValueKey('none'), width: double.infinity);
      }
      return AnimatedSwitcher(
        duration: Motion.switchFor(context),
        switchInCurve: Motion.curve,
        switchOutCurve: Motion.curve,
        layoutBuilder: (current, previous) =>
            Stack(alignment: AlignmentDirectional.centerStart, children: [...previous, ?current]),
        child: shown,
      );
    },
  );
}

class _Bar extends StatelessWidget {
  const _Bar({
    super.key,
    required this.icon,
    required this.words,
    required this.action,
    required this.busy,
    required this.onPressed,
  });

  final IconData icon;
  final String words;
  final String action;
  final bool busy;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: palette.raised,
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: palette.border),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.xs),
          child: Row(
            children: [
              Icon(icon, size: 16, color: palette.muted),
              const SizedBox(width: Space.sm),
              Expanded(
                child: Semantics(
                  liveRegion: true,
                  child: Text(
                    words,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: Font.small, color: palette.text),
                  ),
                ),
              ),
              const SizedBox(width: Space.sm),
              LabelButton(action, busy: busy, onPressed: onPressed),
            ],
          ),
        ),
      ),
    );
  }
}

// Whether a lock state's repository is read-only by default, so the sidebar shows a lock.
bool lockable(RepoLockState? state) =>
    state != null && (state.reason == 'locked' || state.reason == 'unlocked');
