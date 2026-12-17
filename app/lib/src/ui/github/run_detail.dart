// One CI run in a tab of its own (Phase D): its jobs on the left, the chosen job's steps and
// log on the right, stacked on a phone. The failed job is chosen and its failed step open.
// Re-run all, Re-run failed and Cancel use the everyday token. A running run reads again every
// 5 s, only while this tab shows and the window is in front.
import 'dart:async';

import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github_live.dart';
import '../../state/run_detail_state.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../confirm.dart';
import '../layout.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'github_words.dart';
import 'live_parts.dart';
import 'lock_parts.dart';
import 'log_view.dart';
import 'run_parts.dart';
import 'section_parts.dart';

class RunDetailView extends StatefulWidget {
  const RunDetailView({
    super.key,
    required this.workspace,
    required this.repo,
    required this.run,
    this.workflow,
  });

  final Workspace workspace;
  final String repo;
  final int run;
  final String? workflow;

  @override
  State<RunDetailView> createState() => _RunDetailViewState();
}

class _RunDetailViewState extends State<RunDetailView> with WidgetsBindingObserver {
  late final _state = RunDetailState(widget.workspace.backend.github, widget.repo, widget.run);
  Timer? _poll;
  var _inFront = true;
  // The action in flight, to show it working and keep it from being pressed twice.
  String? _acting;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _state.read();
    // A run still going is read again while the window is in front; a finished one never is.
    _poll = Timer.periodic(runPollEvery, (_) {
      if (_inFront && _state.running.value) _state.read();
    });
  }

  @override
  void dispose() {
    _poll?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    _state.dispose();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) =>
      _inFront = state == AppLifecycleState.resumed;

  Future<void> _act(String name, String done, Future<void> Function() call) async {
    setState(() => _acting = name);
    final notices = widget.workspace.notices;
    try {
      await call();
      notices.say(done);
      await _state.read();
    } on Object catch (error) {
      notices.error(failureWords(error));
      if (isOffline(error)) _state.offline.value = true;
    } finally {
      if (mounted) setState(() => _acting = null);
    }
  }

  Future<void> _cancel() async {
    final sure = await confirm(
      context,
      title: 'Cancel this run?',
      body: 'Its jobs stop where they are.',
      action: 'Cancel run',
    );
    if (!sure) return;
    final github = widget.workspace.backend.github;
    await _act('cancel', 'Cancelling the run.', () => github.cancelRun(widget.repo, widget.run));
  }

  Widget _actions() {
    final github = widget.workspace.backend.github;
    return ListenableBuilder(
      listenable: Listenable.merge([_state.running, _state.failed, _state.offline, _state.order]),
      builder: (context, _) {
        final (running, failed, offline) = (
          _state.running.value,
          _state.failed.value,
          _state.offline.value,
        );
        final has = _state.order.value.isNotEmpty;
        return WhenEditable(
          workspace: widget.workspace,
          repo: widget.repo,
          builder: (context, editable) => Wrap(
            spacing: Space.sm,
            runSpacing: Space.sm,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              if (has && running)
                LiveButton(
                  'Cancel run',
                  offline: offline,
                  readOnly: !editable,
                  busy: _acting == 'cancel',
                  onPressed: _acting == null ? _cancel : null,
                ),
              if (has && !running) ...[
                LiveButton(
                  'Re-run all jobs',
                  offline: offline,
                  readOnly: !editable,
                  busy: _acting == 'all',
                  onPressed: _acting == null
                      ? () => _act(
                          'all',
                          'Re-running every job.',
                          () => github.rerunRun(widget.repo, widget.run),
                        )
                      : null,
                ),
                if (failed)
                  LiveButton(
                    'Re-run failed jobs',
                    offline: offline,
                    readOnly: !editable,
                    busy: _acting == 'failed',
                    onPressed: _acting == null
                        ? () => _act(
                            'failed',
                            'Re-running the failed jobs.',
                            () => github.rerunFailedJobs(widget.repo, widget.run),
                          )
                        : null,
                  ),
              ],
              if (offline) const NeedsConnectionNote(),
            ],
          ),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final phone = isPhone(context);
    final jobs = _JobList(state: _state);
    final job = ValueListenableBuilder<int?>(
      valueListenable: _state.selected,
      builder: (context, id, _) => id == null
          ? const SizedBox.shrink()
          : _JobPane(key: ValueKey(id), workspace: widget.workspace, state: _state, id: id),
    );
    return Padding(
      padding: EdgeInsets.fromLTRB(viewSide(context), Space.xl, viewSide(context), 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Semantics(
            header: true,
            child: Text(
              '${widget.workflow ?? 'Run'} #${widget.run}',
              style: TextStyle(
                fontSize: Font.title - 6,
                fontWeight: FontWeight.w600,
                letterSpacing: -0.5,
                color: palette.text,
              ),
            ),
          ),
          const SizedBox(height: Space.xs),
          Row(
            children: [
              _RunChip(state: _state),
              const SizedBox(width: Space.sm),
              Flexible(
                child: Text(
                  widget.repo,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: Font.body, color: palette.muted),
                ),
              ),
            ],
          ),
          const SizedBox(height: Space.md),
          LockBar(workspace: widget.workspace, repos: [widget.repo]),
          _actions(),
          const SizedBox(height: Space.md),
          Expanded(
            child: ListenableBuilder(
              listenable: Listenable.merge([_state.reading, _state.failure, _state.order]),
              builder: (context, _) {
                if (_state.reading.value) {
                  return const Skeleton(label: 'Reading the run');
                }
                final failure = _state.failure.value;
                if (failure != null && _state.order.value.isEmpty) {
                  return EmptyNotice(
                    words: failure,
                    icon: Icons.play_circle_outline,
                    action: 'Try again',
                    onAction: _state.read,
                  );
                }
                if (_state.order.value.isEmpty) {
                  return const EmptyNotice(
                    words: 'This run has no jobs yet.',
                    icon: Icons.play_circle_outline,
                    action: null,
                    onAction: _noop,
                  );
                }
                return phone
                    ? Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          ConstrainedBox(
                            constraints: const BoxConstraints(maxHeight: 180),
                            child: jobs,
                          ),
                          const SizedBox(height: Space.sm),
                          Expanded(child: job),
                        ],
                      )
                    : Row(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          SizedBox(width: 280, child: jobs),
                          const SizedBox(width: Space.lg),
                          Expanded(child: job),
                        ],
                      );
              },
            ),
          ),
        ],
      ),
    );
  }
}

void _noop() {}

// The whole run's state, from its jobs.
class _RunChip extends StatelessWidget {
  const _RunChip({required this.state});

  final RunDetailState state;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([state.running, state.failed, state.order]),
    builder: (context, _) {
      if (state.order.value.isEmpty) return const SizedBox.shrink();
      return switch ((state.running.value, state.failed.value)) {
        (true, _) => const RunStateChip(status: 'in_progress', conclusion: null),
        (_, true) => const RunStateChip(status: 'completed', conclusion: 'failure'),
        _ => const RunStateChip(status: 'completed', conclusion: 'success'),
      };
    },
  );
}

class _JobList extends StatelessWidget {
  const _JobList({required this.state});

  final RunDetailState state;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<List<int>>(
    valueListenable: state.order,
    builder: (context, ids, _) => ListView(
      children: [for (final id in ids) _JobTile(key: ValueKey(id), state: state, id: id)],
    ),
  );
}

// One job: its state, name and how long it took. Only this row redraws when its job changes.
class _JobTile extends StatelessWidget {
  const _JobTile({super.key, required this.state, required this.id});

  final RunDetailState state;
  final int id;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueSelector<int?, bool>(
      listenable: state.selected,
      select: (selected) => selected == id,
      builder: (context, selected, _) => ValueListenableBuilder<JobInfo>(
        valueListenable: state.job(id),
        builder: (context, job, _) => Pressable(
          label:
              '${job.name}: ${runStateWords(job.status, job.conclusion)}'
              '${job.durationSecs == null ? '' : ', ${durationWords(job.durationSecs!)}'}',
          selected: selected,
          fill: selected ? palette.selected : null,
          onPressed: () => state.selected.value = id,
          padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.snug),
          child: ExcludeSemantics(
            child: Row(
              children: [
                StepIcon(status: job.status, conclusion: job.conclusion),
                const SizedBox(width: Space.sm),
                Expanded(
                  child: Text(
                    job.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: Font.ui, color: palette.text),
                  ),
                ),
                if (job.durationSecs case final secs?) ...[
                  const SizedBox(width: Space.sm),
                  Text(
                    durationWords(secs),
                    style: TextStyle(fontSize: Font.small, color: palette.muted),
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }
}

// The chosen job: its name and state above its log.
class _JobPane extends StatelessWidget {
  const _JobPane({super.key, required this.workspace, required this.state, required this.id});

  final Workspace workspace;
  final RunDetailState state;
  final int id;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final listenable = state.job(id);
    return Container(
      decoration: BoxDecoration(
        color: palette.raised,
        borderRadius: BorderRadius.circular(Space.radius + 2),
        border: Border.all(color: palette.border),
      ),
      padding: const EdgeInsets.all(Space.md),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ValueListenableBuilder<JobInfo>(
            valueListenable: listenable,
            builder: (context, job, _) => Wrap(
              spacing: Space.sm,
              runSpacing: Space.sm,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Text(
                  job.name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: Font.heading,
                    fontWeight: FontWeight.w600,
                    color: palette.text,
                  ),
                ),
                RunStateChip(status: job.status, conclusion: job.conclusion),
                LabelButton('Open on GitHub', onPressed: () => workspace.openOnGitHub(job.url)),
              ],
            ),
          ),
          const SizedBox(height: Space.sm),
          Expanded(
            child: LogView(
              workspace: workspace,
              repo: state.repo,
              job: listenable,
              reads: state.reads,
            ),
          ),
        ],
      ),
    );
  }
}
