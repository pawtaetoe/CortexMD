// A CI run in a tab of its own (Phase D): jobs and steps, the log with its failed step open and
// its error line in view, polling only while a job runs and the tab shows, and Re-run all,
// Re-run failed and Cancel with the everyday token, off with the reason when offline.
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/github_live.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/github/log_view.dart';
import 'package:cortexmd/src/ui/github/run_detail.dart';
import 'package:cortexmd/src/ui/github/runs_view.dart';
import 'package:cortexmd/src/ui/github/status_chip.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _jobUrl = 'https://github.com/octo/notes/actions/runs/301/job/7001';
const _errorLine = 'error: assertion failed in week_test';

JobInfo _job(
  int id,
  String name, {
  String status = 'completed',
  String? conclusion,
  int? secs = 40,
}) => JobInfo(
  id: id,
  name: name,
  status: status,
  conclusion: conclusion,
  durationSecs: secs,
  steps: [
    StepInfo(number: 1, name: 'Set up job', status: 'completed', conclusion: 'success'),
    StepInfo(number: 2, name: 'Run tests', status: status, conclusion: conclusion),
  ],
  url: _jobUrl,
);

// A log whose second section holds 600 lines before its error, so it only shows by scrolling.
JobLog _failedLog({bool cut = false}) => JobLog(
  sections: [
    LogSection(
      title: 'Set up job',
      lines: [LogLine(text: 'Runner: ubuntu-24.04', error: false, depth: 0)],
      hasError: false,
    ),
    LogSection(
      title: 'Run tests',
      lines: [
        for (var at = 0; at < 600; at++) LogLine(text: 'test line $at', error: false, depth: 0),
        LogLine(text: _errorLine, error: true, depth: 0),
        for (var at = 0; at < 50; at++) LogLine(text: 'after line $at', error: false, depth: 0),
      ],
      hasError: true,
    ),
    LogSection(
      title: 'Post job cleanup',
      lines: [LogLine(text: 'Cleaning up', error: false, depth: 0)],
      hasError: false,
    ),
  ],
  firstError: 1,
  cut: cut,
  url: _jobUrl,
);

// Run 301 (failed) with a failing and a passing job; run 300 is still going.
FakeBackend _withJobs() {
  final fake = FakeBackend();
  fake.github.jobsOf[301] = [
    _job(7001, 'build', conclusion: 'failure'),
    _job(7002, 'lint', conclusion: 'success', secs: 12),
  ];
  fake.github.logOf[7001] = _failedLog();
  fake.github.logOf[7002] = JobLog(
    sections: [
      LogSection(
        title: 'Run lint',
        lines: [LogLine(text: 'No problems', error: false, depth: 0)],
        hasError: false,
      ),
    ],
    cut: false,
    url: _jobUrl,
  );
  fake.github.jobsOf[300] = [
    _job(7100, 'package', status: 'in_progress', conclusion: null, secs: null),
  ];
  fake.github.logOf[7100] = JobLog(
    sections: [
      LogSection(
        title: 'Run package',
        lines: [LogLine(text: 'Packing', error: false, depth: 0)],
        hasError: false,
      ),
    ],
    cut: false,
    url: _jobUrl,
  );
  return fake;
}

Future<FakeBackend> _openRun(
  WidgetTester tester, {
  FakeBackend? backend,
  int run = 301,
  Size size = const Size(1440, 900),
}) async {
  final fake = await pumpShell(tester, backend: backend ?? _withJobs(), size: size);
  shellWorkspace(tester).openRun(localSection, 'octo/notes', run, 'CI');
  await tester.pumpAndSettle();
  return fake;
}

Finder _inRun(String text) =>
    find.descendant(of: find.byType(RunDetailView), matching: find.text(text));

LabelButton _button(WidgetTester tester, String label) =>
    tester.widget<LabelButton>(find.widgetWithText(LabelButton, label));

void main() {
  group('A run’s saved tab', () {
    test('saves with its repository and run, and comes back', () {
      final tabs = TabsState()
        ..openView(const RunDetailTarget('space:team', 'Team', 'octo/notes', 301, 'CI'));
      final saved = tabs.snapshot();
      expect((saved['tabs']! as List).last, {
        'view': 'run',
        'section': 'space:team',
        'name': 'Team',
        'repo': 'octo/notes',
        'run': 301,
        'workflow': 'CI',
      });
      final restored = TabsState()..restore(saved, (_) => true);
      expect(
        restored.current.value,
        const RunDetailTarget('space:team', 'Team', 'octo/notes', 301),
      );
    });

    test('a saved run without its repository is dropped', () {
      final tabs = TabsState()
        ..restore({
          'active': 0,
          'tabs': [
            {'view': 'run', 'section': 'local', 'run': 301},
          ],
        }, (_) => true);
      expect(tabs.current.value, isA<NewTabTarget>());
    });

    test('another run of the same section takes the same tab', () {
      final tabs = TabsState()
        ..openView(const RunDetailTarget('local', 'Local', 'octo/notes', 301))
        ..openView(const RunDetailTarget('local', 'Local', 'octo/notes', 300));
      expect(tabs.tabs.value.where((tab) => tab.target.value is RunDetailTarget), hasLength(1));
      expect((tabs.current.value as RunDetailTarget).run, 300);
    });

    test('is titled by its workflow and number', () {
      expect(tabTitle(const RunDetailTarget('local', 'Local', 'octo/notes', 301, 'CI')), 'CI #301');
      expect(
        tabTitle(const RunDetailTarget('space:team', 'Team', 'octo/notes', 7)),
        'Run #7: Team',
      );
    });
  });

  group('A run’s tab', () {
    testWidgets('opens from a row in CI runs, in a tab of the section', (tester) async {
      final fake = await pumpShell(tester, backend: _withJobs());
      final workspace = shellWorkspace(tester)..openRuns(localSection);
      await tester.pumpAndSettle();
      await tester.tap(find.byType(RunRow).first);
      await tester.pumpAndSettle();
      expect(
        workspace.tabs.current.value,
        const RunDetailTarget(localSection, 'Local', 'octo/notes', 301),
      );
      expect(find.byType(RunDetailView), findsOneWidget);
      expect(fake.openedLinks, isEmpty);
    });

    testWidgets('lets two sections each have a run open', (tester) async {
      await pumpShell(tester, backend: _withJobs());
      final workspace = shellWorkspace(tester)
        ..openRun(localSection, 'octo/notes', 301)
        ..openRun('space:team', 'octo/notes', 301)
        ..openRun(localSection, 'octo/notes', 300);
      await tester.pumpAndSettle();
      final runTabs = [
        for (final tab in workspace.tabs.tabs.value)
          if (tab.target.value case final RunDetailTarget target) target.run,
      ];
      // Local's tab moved to run 300 rather than a third opening.
      expect(runTabs, unorderedEquals([300, 301]));
    });

    testWidgets('lists the jobs, and opens the failed one', (tester) async {
      await _openRun(tester);
      expect(_inRun('build'), findsWidgets);
      expect(_inRun('lint'), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('^build: Failed')), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('^lint: Succeeded')), findsOneWidget);
      // The failed job's log is the one showing.
      expect(_inRun(_errorLine), findsOneWidget);
      expect(_inRun('No problems'), findsNothing);
    });

    testWidgets('opens the failed step with its first error line in view', (tester) async {
      await _openRun(tester);
      expect(_inRun(_errorLine), findsOneWidget);
      // The 600 lines before it are scrolled past, and the folded sections stay folded.
      expect(_inRun('test line 0'), findsNothing);
      expect(_inRun('Runner: ubuntu-24.04'), findsNothing);
    });

    testWidgets('marks an error line in words, not only colour', (tester) async {
      await _openRun(tester);
      expect(
        find.descendant(of: find.byType(RunDetailView), matching: find.bySemanticsLabel('Error')),
        findsWidgets,
      );
    });

    testWidgets('opens a folded section with a tap', (tester) async {
      await _openRun(tester);
      // The log opened at the error, so the first section is back up the page.
      await tester.scrollUntilVisible(
        _inRun('Set up job'),
        -300,
        scrollable: find
            .descendant(of: find.byType(LogView), matching: find.byType(Scrollable))
            .last,
      );
      await tester.tap(_inRun('Set up job'));
      await tester.pumpAndSettle();
      expect(_inRun('Runner: ubuntu-24.04'), findsOneWidget);
      await tester.tap(_inRun('Set up job'));
      await tester.pumpAndSettle();
      expect(_inRun('Runner: ubuntu-24.04'), findsNothing);
    });

    testWidgets('picking another job shows its log', (tester) async {
      await _openRun(tester);
      await tester.tap(_inRun('lint'));
      await tester.pumpAndSettle();
      expect(_inRun('Run lint'), findsOneWidget);
      expect(_inRun(_errorLine), findsNothing);
    });

    testWidgets('says when only the last 2 MB was kept, and links to the whole log', (
      tester,
    ) async {
      final fake = _withJobs();
      fake.github.logOf[7001] = _failedLog(cut: true);
      await _openRun(tester, backend: fake);
      expect(_inRun('Only the last 2 MB of this log is shown.'), findsOneWidget);
      await tester.tap(_inRun('Open full log on github.com'));
      await tester.pumpAndSettle();
      expect(fake.openedLinks, [_jobUrl]);
    });

    testWidgets('a whole log has no link to the full one', (tester) async {
      await _openRun(tester);
      expect(_inRun('Open full log on github.com'), findsNothing);
    });

    testWidgets('a job with no log yet says so, and Try again reads it', (tester) async {
      final fake = _withJobs();
      fake.github.logOf.remove(7001);
      await _openRun(tester, backend: fake);
      expect(_inRun('No log yet.'), findsOneWidget);
      fake.github.logOf[7001] = _failedLog();
      await tester.tap(_inRun('Try again'));
      await tester.pumpAndSettle();
      expect(_inRun(_errorLine), findsOneWidget);
    });

    testWidgets('stacks the jobs over the log on a phone', (tester) async {
      await _openRun(tester, size: const Size(390, 844));
      final jobs = tester.getTopLeft(_inRun('lint'));
      final log = tester.getTopLeft(_inRun(_errorLine));
      expect(log.dy, greaterThan(jobs.dy));
      expect(tester.takeException(), isNull);
    });

    testWidgets('lays the jobs left of the log on a computer', (tester) async {
      await _openRun(tester);
      expect(
        tester.getTopLeft(_inRun('lint')).dx,
        lessThan(tester.getTopLeft(_inRun(_errorLine)).dx),
      );
    });
  });

  group('How a run ended, by its jobs', () {
    for (final (ends, words, tone) in [
      (['success', 'success'], 'Succeeded', ChipTone.good),
      (['success', 'skipped'], 'Succeeded', ChipTone.good),
      (['skipped', 'skipped'], 'Skipped', ChipTone.neutral),
      (['neutral'], 'Neutral', ChipTone.neutral),
      (['skipped', 'neutral'], 'Neutral', ChipTone.neutral),
      (['success', 'action_required'], 'Action required', ChipTone.neutral),
      (['action_required', 'cancelled'], 'Cancelled', ChipTone.neutral),
      (['success', 'cancelled'], 'Cancelled', ChipTone.neutral),
      (['cancelled', 'timed_out'], 'Timed out', ChipTone.bad),
      (['timed_out', 'failure'], 'Failed', ChipTone.bad),
    ]) {
      testWidgets('${ends.join(' and ')} reads “$words”', (tester) async {
        final fake = _withJobs();
        fake.github.jobsOf[301] = [
          for (final (at, end) in ends.indexed) _job(7001 + at, 'job $at', conclusion: end),
        ];
        await _openRun(tester, backend: fake);
        // The first chip is the run's; the open job's comes after it.
        final chip = tester.widget<StatusChip>(
          find.descendant(of: find.byType(RunDetailView), matching: find.byType(StatusChip)).first,
        );
        expect((chip.text, chip.tone), (words, tone));
        // Only jobs that failed can be run again on their own.
        expect(_inRun('Re-run failed jobs'), tone == ChipTone.bad ? findsOneWidget : findsNothing);
      });
    }

    testWidgets('a job that timed out is the one opened, in red', (tester) async {
      final fake = _withJobs();
      fake.github.jobsOf[301] = [
        _job(7002, 'lint', conclusion: 'success'),
        _job(7001, 'build', conclusion: 'timed_out'),
      ];
      await _openRun(tester, backend: fake);
      expect(_inRun(_errorLine), findsOneWidget);
      final chips = tester.widgetList<StatusChip>(
        find.descendant(of: find.byType(RunDetailView), matching: find.byType(StatusChip)),
      );
      expect(
        [for (final chip in chips) (chip.text, chip.tone)],
        [('Timed out', ChipTone.bad), ('Timed out', ChipTone.bad)],
      );
    });
  });

  group('A running job', () {
    testWidgets('reads again every 5 s while its tab shows', (tester) async {
      final fake = await _openRun(tester, run: 300);
      expect(fake.github.jobReads, [300]);
      await tester.pump(const Duration(seconds: 5));
      await tester.pump(const Duration(seconds: 5));
      expect(fake.github.jobReads, [300, 300, 300]);
    });

    testWidgets('a finished run is never read again', (tester) async {
      final fake = await _openRun(tester);
      await tester.pump(const Duration(seconds: 20));
      expect(fake.github.jobReads, [301]);
    });

    testWidgets('stops reading once its tab is left', (tester) async {
      final fake = await _openRun(tester, run: 300);
      shellWorkspace(tester).openRuns(localSection);
      await tester.pumpAndSettle();
      expect(find.byType(RunDetailView), findsNothing);
      final reads = fake.github.jobReads.length;
      await tester.pump(const Duration(seconds: 15));
      expect(fake.github.jobReads, hasLength(reads));
    });

    testWidgets('stops reading while the window is in the background', (tester) async {
      final fake = await _openRun(tester, run: 300);
      for (final state in [
        AppLifecycleState.inactive,
        AppLifecycleState.hidden,
        AppLifecycleState.paused,
      ]) {
        tester.binding.handleAppLifecycleStateChanged(state);
      }
      await tester.pump(const Duration(seconds: 15));
      expect(fake.github.jobReads, [300]);
      for (final state in [
        AppLifecycleState.hidden,
        AppLifecycleState.inactive,
        AppLifecycleState.resumed,
      ]) {
        tester.binding.handleAppLifecycleStateChanged(state);
      }
      await tester.pump(const Duration(seconds: 5));
      expect(fake.github.jobReads, [300, 300]);
    });

    testWidgets('a step ticking over redraws that job’s row alone', (tester) async {
      final fake = _withJobs();
      fake.github.jobsOf[300] = [
        _job(7100, 'package', status: 'in_progress', conclusion: null, secs: null),
        _job(7101, 'docs', status: 'in_progress', conclusion: null, secs: null),
      ];
      fake.github.logOf[7101] = fake.github.logOf[7100]!;
      await _openRun(tester, backend: fake, run: 300);
      // `package` is the one showing; `docs` is the one that changes.
      fake.github.jobsOf[300] = [
        _job(7100, 'package', status: 'in_progress', conclusion: null, secs: null),
        _job(7101, 'docs', status: 'completed', conclusion: 'success', secs: 9),
      ];
      final counts = BuildCounts()..start();
      await tester.pump(const Duration(seconds: 5));
      counts.stop();
      // The `docs` row and nothing else listening to a job: not `package`'s row or header.
      expect(counts.of(ValueListenableBuilder<JobInfo>), 1);
    });
  });

  group('Run actions', () {
    testWidgets('Re-run all and Re-run failed use the everyday token', (tester) async {
      final fake = await _openRun(tester);
      await tester.tap(_inRun('Re-run failed jobs'));
      await tester.pumpAndSettle();
      expect(fake.github.runActions, ['rerun failed 301']);
      await tester.tap(_inRun('Re-run all jobs'));
      await tester.pumpAndSettle();
      expect(fake.github.runActions, ['rerun failed 301', 'rerun 301']);
      expect(fake.repoAdmin.calls, isEmpty);
    });

    testWidgets('a run that passed offers Re-run all and no Re-run failed', (tester) async {
      final fake = _withJobs();
      fake.github.jobsOf[301] = [_job(7002, 'lint', conclusion: 'success')];
      await _openRun(tester, backend: fake);
      expect(_inRun('Re-run all jobs'), findsOneWidget);
      expect(_inRun('Re-run failed jobs'), findsNothing);
    });

    testWidgets('Cancel asks first, then stops a running run', (tester) async {
      final fake = await _openRun(tester, run: 300);
      expect(_inRun('Re-run all jobs'), findsNothing);
      await tester.tap(_inRun('Cancel run'));
      await tester.pumpAndSettle();
      expect(fake.github.runActions, isEmpty);
      await tester.tap(
        find.descendant(of: find.byType(PanelCard), matching: find.text('Cancel run')),
      );
      await tester.pumpAndSettle();
      expect(fake.github.runActions, ['cancel 300']);
    });

    testWidgets('a token without Actions access is told which permission to add', (tester) async {
      final fake = await _openRun(tester);
      const words =
          'This token can’t re-run jobs. In GitHub → Settings → Developer settings → '
          'Fine-grained tokens, give it Actions: Read and write.';
      fake.github.writeFailures['rerunFailedJobs'] = const BridgeError(
        code: 'POLICY_DENIED',
        message: words,
      );
      await tester.tap(_inRun('Re-run failed jobs'));
      await tester.pumpAndSettle();
      expect(find.text(words), findsOneWidget);
      expect(fake.github.runActions, isEmpty);
    });

    testWidgets('a refusal from GitHub is said in its own words', (tester) async {
      final fake = await _openRun(tester, run: 300);
      const words = 'Cannot cancel a workflow run that is completed.';
      fake.github.writeFailures['cancelRun'] = const BridgeError(code: 'CONFLICT', message: words);
      await tester.tap(_inRun('Cancel run'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(of: find.byType(PanelCard), matching: find.text('Cancel run')),
      );
      await tester.pumpAndSettle();
      expect(find.text(words), findsOneWidget);
    });

    testWidgets('offline turns the buttons off and says why', (tester) async {
      final fake = await _openRun(tester);
      fake.github.liveOffline = true;
      await tester.tap(_inRun('Re-run all jobs'));
      await tester.pumpAndSettle();
      expect(find.text('GitHub can’t be reached.'), findsOneWidget);
      expect(_button(tester, 'Re-run all jobs').onPressed, isNull);
      expect(_button(tester, 'Re-run failed jobs').onPressed, isNull);
      expect(_inRun('Needs a connection.'), findsOneWidget);
      expect(fake.github.runActions, isEmpty);
    });

    testWidgets('Try again turns the buttons back on once GitHub can be reached', (tester) async {
      final fake = await _openRun(tester);
      fake.github.liveOffline = true;
      await tester.tap(_inRun('Re-run all jobs'));
      await tester.pumpAndSettle();

      // Still out of reach: the note stays, for another go.
      await tester.tap(_inRun('Try again'));
      await tester.pumpAndSettle();
      expect(_inRun('Needs a connection.'), findsOneWidget);
      expect(_button(tester, 'Re-run all jobs').onPressed, isNull);

      fake.github.liveOffline = false;
      await tester.tap(_inRun('Try again'));
      await tester.pumpAndSettle();
      expect(_inRun('Needs a connection.'), findsNothing);
      expect(_button(tester, 'Re-run all jobs').onPressed, isNotNull);
      expect(_button(tester, 'Re-run failed jobs').onPressed, isNotNull);
      // It read the run; it re-ran nothing by itself.
      expect(fake.github.runActions, isEmpty);
    });

    testWidgets('a run that can’t be read says so, with Try again', (tester) async {
      final fake = _withJobs()..github.liveOffline = true;
      await _openRun(tester, backend: fake);
      expect(_inRun('GitHub can’t be reached.'), findsOneWidget);
      fake.github.liveOffline = false;
      await tester.tap(_inRun('Try again'));
      await tester.pumpAndSettle();
      expect(_inRun('lint'), findsOneWidget);
    });
  });
}
