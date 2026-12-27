// One CI run's jobs (Phase D): read live, and read again every few seconds while a job runs
// and its tab shows. Each job is its own listenable, so a step ticking over redraws that job's
// row alone, and the job list changes only when jobs come or go.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/github_calls.dart';
import '../rust/api/github_live.dart';

// How often a running run is read again.
const runPollEvery = Duration(seconds: 5);

// What decides a run's conclusion when any of its jobs ended so, first to last.
const _decisive = ['failure', 'timed_out', 'cancelled', 'action_required', 'success'];

// Whether a run or job ended so that its failed jobs can be re-run.
bool didFail(String? conclusion) => conclusion == 'failure' || conclusion == 'timed_out';

class RunDetailState {
  RunDetailState(this._github, this.repo, this.run);

  final GitHubCalls _github;
  final String repo;
  final int run;
  // The jobs' ids in the run's order.
  final order = ValueNotifier<List<int>>(const []);
  final _jobs = <int, ValueNotifier<JobInfo>>{};
  // True until the first read finishes.
  final reading = ValueNotifier<bool>(true);
  final failure = ValueNotifier<String?>(null);
  // Whether GitHub couldn't be reached, which turns the run actions off.
  final offline = ValueNotifier<bool>(false);
  // The job whose log shows.
  final selected = ValueNotifier<int?>(null);
  // Whether any job is queued or going, and whether any failed.
  final running = ValueNotifier<bool>(false);
  final failed = ValueNotifier<bool>(false);
  // How the run ended, worked out from its jobs.
  final conclusion = ValueNotifier<String?>(null);
  // Counts the reads, for an open log of a running job to read again.
  final reads = ValueNotifier<int>(0);

  ValueListenable<JobInfo> job(int id) => _jobs[id]!;

  JobInfo? get chosen => selected.value == null ? null : _jobs[selected.value]?.value;

  var _disposed = false;

  Future<void> read() async {
    try {
      final jobs = await _github.runJobs(repo, run);
      if (_disposed) return;
      _apply(jobs);
      failure.value = null;
      offline.value = false;
    } on Object catch (error) {
      if (_disposed) return;
      failure.value = failureWords(error);
      offline.value = isOffline(error);
    }
    reading.value = false;
    reads.value++;
  }

  void _apply(List<JobInfo> jobs) {
    final ids = [for (final each in jobs) each.id];
    for (final each in jobs) {
      final known = _jobs[each.id];
      if (known == null) {
        _jobs[each.id] = ValueNotifier(each);
      } else if (!_same(known.value, each)) {
        known.value = each;
      }
    }
    _jobs.removeWhere((id, _) => !ids.contains(id));
    if (!listEquals(ids, order.value)) order.value = ids;
    running.value = jobs.any((each) => each.status != 'completed');
    failed.value = jobs.any((each) => didFail(each.conclusion));
    conclusion.value = _conclusionOf(jobs);
    if (!ids.contains(selected.value)) selected.value = _firstToShow(jobs);
  }

  // Never says success unless a job succeeded: skipped jobs alone make a skipped run.
  static String? _conclusionOf(List<JobInfo> jobs) {
    final ends = {for (final each in jobs) ?each.conclusion};
    for (final each in _decisive) {
      if (ends.contains(each)) return each;
    }
    return ends.length > 1 ? 'neutral' : ends.firstOrNull;
  }

  // Whether a read brought nothing new for a job; the steps are compared one by one.
  static bool _same(JobInfo was, JobInfo now) =>
      was.id == now.id &&
      was.name == now.name &&
      was.status == now.status &&
      was.conclusion == now.conclusion &&
      was.startedAt == now.startedAt &&
      was.durationSecs == now.durationSecs &&
      was.url == now.url &&
      listEquals(was.steps, now.steps);

  // The failed job, else one still going, else the first.
  static int? _firstToShow(List<JobInfo> jobs) {
    if (jobs.isEmpty) return null;
    final failed = jobs.where((each) => didFail(each.conclusion));
    if (failed.isNotEmpty) return failed.first.id;
    final going = jobs.where((each) => each.status != 'completed');
    return (going.isNotEmpty ? going.first : jobs.first).id;
  }

  void dispose() {
    _disposed = true;
    for (final notifier in [
      order,
      reading,
      failure,
      offline,
      selected,
      running,
      failed,
      conclusion,
      reads,
    ]) {
      notifier.dispose();
    }
    for (final job in _jobs.values) {
      job.dispose();
    }
  }
}
