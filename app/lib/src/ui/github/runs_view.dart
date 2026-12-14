// A section's CI runs (space-repos plan, Phase C): the latest runs of all its repositories,
// newest first, read live from GitHub. A row opens the run's logs on github.com. Re-run and
// cancel are admin actions, so they show only when an admin key is set.
import 'package:flutter/material.dart';

import '../../rust/api/github_live.dart';
import '../../state/runs_state.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../pressable.dart';
import '../tokens.dart';
import 'github_words.dart';
import 'issue_parts.dart';
import 'run_actions.dart';
import 'section_parts.dart';
import 'status_chip.dart';

class RunsView extends StatefulWidget {
  const RunsView({super.key, required this.workspace, required this.section});

  final Workspace workspace;
  // The section whose repositories it shows: `local` or `space:<slug>`.
  final String section;

  @override
  State<RunsView> createState() => _RunsViewState();
}

class _RunsViewState extends State<RunsView> {
  late final RunsState _runs = widget.workspace.runsOf(widget.section);

  @override
  void initState() {
    super.initState();
    _runs.open();
  }

  @override
  Widget build(BuildContext context) => SectionFrame(
    title: 'CI runs',
    filter: RepoFilter(scope: _runs.scope, onChoose: _runs.chooseRepo),
    actions: [RefreshButton(refresh: _runs.refresh)],
    body: SectionListing<RunInfo>(
      workspace: widget.workspace,
      list: _runs,
      reading: 'Reading CI runs',
      empty: () => 'No CI runs yet in ${_runs.scope.covered}.',
      emptyIcon: Icons.play_circle_outline,
      row: (context, run) => RunRow(
        workspace: widget.workspace,
        run: run,
        showRepo: _runs.scope.repos.value.length >= 2,
        onChanged: _runs.reload,
      ),
    ),
  );
}

class RunRow extends StatelessWidget {
  const RunRow({
    super.key,
    required this.workspace,
    required this.run,
    required this.showRepo,
    required this.onChanged,
  });

  final Workspace workspace;
  final RunInfo run;
  // Whether the section has several repositories, so each row names its own.
  final bool showRepo;
  // Reads the runs again after one was re-run or cancelled.
  final VoidCallback onChanged;

  Future<void> _rerun() async {
    if (await rerunRun(workspace, run.repo, run.id, run.workflow)) onChanged();
  }

  Future<void> _cancel(BuildContext context) async {
    final stopped = await cancelRun(
      context,
      workspace,
      run.repo,
      run.id,
      workflow: run.workflow,
      branch: run.branch,
    );
    if (stopped) onChanged();
  }

  StatusChip get _state {
    final words = runStateWords(run.status, run.conclusion);
    return switch ((run.status, run.conclusion)) {
      (_, 'success') => StatusChip(
        icon: Icons.check_circle_outline,
        text: words,
        tone: ChipTone.good,
      ),
      (_, 'failure') => StatusChip(icon: Icons.cancel_outlined, text: words, tone: ChipTone.bad),
      (_, String _) => StatusChip(icon: Icons.block, text: words),
      ('in_progress' || 'queued', _) => StatusChip(
        icon: Icons.hourglass_empty,
        text: words,
        tone: ChipTone.waiting,
      ),
      _ => StatusChip(icon: Icons.hourglass_empty, text: words),
    };
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final detail = TextStyle(fontSize: Font.small, color: palette.muted);
    final duration = run.durationSecs;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.xxs),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Pressable(
            label:
                '${run.workflow ?? 'Run'}: ${runStateWords(run.status, run.conclusion)}'
                '${run.branch == null ? '' : ', ${run.branch}'}. Opens the logs on GitHub',
            onPressed: () => workspace.openOnGitHub(run.url),
            padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.snug),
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
                      _state,
                      if (showRepo) LabelPill(run.repo),
                      Text(
                        [
                          ?run.branch,
                          if (duration != null) durationWords(duration),
                          agoWords(run.createdAt, DateTime.now()),
                        ].join(' · '),
                        style: detail,
                      ),
                    ],
                  ),
                ],
              ),
            ),
          ),
          // Re-run and cancel are admin actions, so an admin key has to be set.
          if (canRerun(run.conclusion) || canCancel(run.status))
            ValueListenableBuilder<bool>(
              valueListenable: workspace.links.canManage,
              builder: (context, canManage, _) => !canManage
                  ? const SizedBox.shrink()
                  : Padding(
                      padding: const EdgeInsets.fromLTRB(Space.sm, Space.xs, Space.sm, Space.xs),
                      child: Wrap(
                        spacing: Space.sm,
                        runSpacing: Space.sm,
                        children: [
                          if (canRerun(run.conclusion))
                            LabelButton('Re-run failed jobs', onPressed: _rerun),
                          if (canCancel(run.status))
                            LabelButton('Cancel…', onPressed: () => _cancel(context)),
                        ],
                      ),
                    ),
            ),
        ],
      ),
    );
  }
}
