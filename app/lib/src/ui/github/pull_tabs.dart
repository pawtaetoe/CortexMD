// A pull request's Commits and Checks tabs (Phase D): each read live once when first shown,
// as a lazy list. A check opens the run's jobs and logs in the section's run tab.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github_live.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/pressable.dart';
import '../settings/settings_parts.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'github_words.dart';
import 'run_parts.dart';

class PullCommitsTab extends StatelessWidget {
  const PullCommitsTab({super.key, required this.workspace, required this.pull});

  final Workspace workspace;
  final String pull;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return _Listed<PullCommit>(
      read: () => workspace.backend.github.pullCommits(pull),
      reading: 'Reading commits',
      empty: 'No commits.',
      row: (context, commit) {
        final sha = commit.sha.length > 7 ? commit.sha.substring(0, 7) : commit.sha;
        return Padding(
          padding: const EdgeInsets.symmetric(vertical: Space.snug, horizontal: Space.xs),
          child: Semantics(
            container: true,
            label: 'Commit ${commit.title}',
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  commit.title,
                  style: TextStyle(fontSize: Font.ui + 1, color: palette.text),
                ),
                const SizedBox(height: Space.xs),
                Text(
                  [
                    ?commit.author,
                    agoWords(commit.authoredAt, DateTime.now().toUtc()),
                    sha,
                  ].join(' · '),
                  style: TextStyle(fontSize: Font.small, color: palette.muted),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}

class PullChecksTab extends StatelessWidget {
  const PullChecksTab({
    super.key,
    required this.workspace,
    required this.section,
    required this.pull,
  });

  final Workspace workspace;
  // The section whose run tab a check opens in.
  final String section;
  final String pull;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return _Listed<RunInfo>(
      read: () => workspace.backend.github.pullChecks(pull),
      reading: 'Reading checks',
      empty: 'No checks have run.',
      row: (context, run) {
        final duration = run.durationSecs;
        return Pressable(
          label:
              '${run.workflow ?? 'Run'}: ${runStateWords(run.status, run.conclusion)}. '
              'Opens its jobs and logs',
          onPressed: () => workspace.openRun(section, run.repo, run.id, run.workflow),
          padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.snug),
          child: ExcludeSemantics(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  run.workflow ?? 'Run',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: Font.ui + 1, color: palette.text),
                ),
                const SizedBox(height: Space.xs),
                Wrap(
                  spacing: Space.xs,
                  runSpacing: Space.xs,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    RunStateChip(status: run.status, conclusion: run.conclusion),
                    Text(
                      [
                        ?run.branch,
                        if (duration != null) durationWords(duration),
                        agoWords(run.createdAt, DateTime.now().toUtc()),
                      ].join(' · '),
                      style: TextStyle(fontSize: Font.small, color: palette.muted),
                    ),
                  ],
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}

// A list read once when shown: a skeleton while it reads, the failure with Try again, or rows.
class _Listed<T> extends StatefulWidget {
  const _Listed({
    required this.read,
    required this.reading,
    required this.empty,
    required this.row,
  });

  final Future<List<T>> Function() read;
  // What screen readers say while it reads.
  final String reading;
  final String empty;
  final Widget Function(BuildContext context, T item) row;

  @override
  State<_Listed<T>> createState() => _ListedState<T>();
}

class _ListedState<T> extends State<_Listed<T>> {
  List<T>? _items;
  String? _failure;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    setState(() {
      _items = null;
      _failure = null;
    });
    try {
      final items = await widget.read();
      if (mounted) setState(() => _items = items);
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    }
  }

  @override
  Widget build(BuildContext context) {
    final items = _items;
    if (_failure != null) {
      return Padding(
        padding: const EdgeInsets.all(Space.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            FailureLine(_failure!),
            const SizedBox(height: Space.md),
            LabelButton('Try again', onPressed: _load),
          ],
        ),
      );
    }
    if (items == null) {
      return Padding(
        padding: const EdgeInsets.all(Space.lg),
        child: Skeleton(label: widget.reading, rows: 3),
      );
    }
    if (items.isEmpty) {
      return Padding(
        padding: const EdgeInsets.all(Space.lg),
        child: Text(
          widget.empty,
          style: TextStyle(fontSize: Font.ui, color: Palette.of(context).muted),
        ),
      );
    }
    return ListView.builder(
      padding: const EdgeInsets.all(Space.md),
      itemCount: items.length,
      itemBuilder: (context, at) => widget.row(context, items[at]),
    );
  }
}
