// What the Code tab's items share (Phase D): the gate that waits for the section's repository
// and branches, the branch picker, a one-off live read with its skeleton and Try again, and
// sizes in words.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github_live.dart';
import '../../state/code_state.dart';
import '../../state/section_scope.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../settings/settings_parts.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'section_parts.dart';

// "512 B", "3.4 KB", "52 MB": bytes in the words a file listing uses.
String sizeWords(int bytes) {
  if (bytes < 1000) return '$bytes B';
  const units = ['KB', 'MB', 'GB'];
  var size = bytes / 1000;
  var unit = 0;
  while (size >= 1000 && unit < units.length - 1) {
    size /= 1000;
    unit++;
  }
  final shown = size < 10 ? size.toStringAsFixed(1) : size.toStringAsFixed(0);
  return '${shown.endsWith('.0') ? shown.substring(0, shown.length - 2) : shown} ${units[unit]}';
}

// The first seven characters of a commit's id.
String shortSha(String sha) => sha.length > 7 ? sha.substring(0, 7) : sha;

// Shows `builder` once the section's repository and its branches are read, the words for why
// not before that. `builder` starts again, and so reads again, when the repository or the
// branch changes.
class CodeGate extends StatelessWidget {
  const CodeGate({super.key, required this.workspace, required this.code, required this.builder});

  final Workspace workspace;
  final CodeState code;
  final Widget Function(BuildContext context, String repo, String branch) builder;

  @override
  Widget build(BuildContext context) {
    final branches = code.branches;
    return ListenableBuilder(
      listenable: Listenable.merge([
        branches.shown,
        code.branch,
        branches.scope.repo,
        code.refreshed,
      ]),
      builder: (context, _) {
        final shown = branches.shown.value;
        final repo = code.repo;
        final branch = code.branchName;
        return AnimatedSwitcher(
          duration: Motion.switchFor(context),
          switchInCurve: Motion.curve,
          switchOutCurve: Motion.curve,
          child: KeyedSubtree(
            key: ValueKey(
              shown is ShownReady<BranchInfo>
                  ? 'ready:$repo@$branch#${code.refreshed.value}'
                  : shown.runtimeType,
            ),
            child: switch (shown) {
              ShownReading() => const Skeleton(label: 'Reading branches'),
              ShownSetup(:final words, :final inSettings) => EmptyNotice(
                words: words,
                icon: AppIcons.githubCode,
                action: inSettings ? 'Open Settings' : null,
                onAction: workspace.openSettings,
              ),
              ShownFailed(:final words) => EmptyNotice(
                words: words,
                icon: AppIcons.githubCode,
                action: 'Try again',
                onAction: branches.retry,
              ),
              ShownReady() when repo == null || branch == null => EmptyNotice(
                words: 'No branches in ${branches.scope.covered}.',
                icon: AppIcons.githubCode,
                action: null,
                onAction: () {},
              ),
              ShownReady() => builder(context, repo!, branch!),
            },
          ),
        );
      },
    );
  }
}

// The branch Files and Commits read, from the repository's branches.
class BranchPicker extends StatelessWidget {
  const BranchPicker({super.key, required this.code});

  final CodeState code;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([code.branch, code.branches.shown]),
      builder: (context, _) {
        final shown = code.branches.shown.value;
        final name = code.branchName;
        if (shown is! ShownReady<BranchInfo> || name == null) return const SizedBox.shrink();
        return Builder(
          builder: (context) => Pressable(
            label: 'Branch: $name',
            onPressed: () => showMenuFrom(context, [
              for (final each in shown.items)
                MenuEntry(
                  each.name,
                  () => code.branch.value = each.name,
                  checked: each.name == name,
                ),
            ]),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(AppIcons.gitBranch, size: 16, color: palette.muted),
                const SizedBox(width: Space.xs),
                Flexible(
                  child: Text(
                    name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: Font.body, color: palette.text),
                  ),
                ),
                Icon(AppIcons.dropdown, size: 18, color: palette.muted),
              ],
            ),
          ),
        );
      },
    );
  }
}

// A live read shown when it arrives: a skeleton while it reads, or what failed with Try again.
// Give it a key that changes with what it reads.
class Loaded<T> extends StatefulWidget {
  const Loaded({super.key, required this.load, required this.reading, required this.builder});

  final Future<T> Function() load;
  // What screen readers say while it reads.
  final String reading;
  final Widget Function(BuildContext context, T value) builder;

  @override
  State<Loaded<T>> createState() => _LoadedState<T>();
}

class _LoadedState<T> extends State<Loaded<T>> {
  T? _value;
  String? _failure;

  @override
  void initState() {
    super.initState();
    _read();
  }

  Future<void> _read() async {
    setState(() => _failure = null);
    try {
      final value = await widget.load();
      if (mounted) setState(() => _value = value);
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    }
  }

  @override
  Widget build(BuildContext context) {
    final failure = _failure;
    if (failure != null) return FailureRetry(failure, onRetry: _read);
    final value = _value;
    if (value == null) return Skeleton(label: widget.reading);
    return widget.builder(context, value);
  }
}
