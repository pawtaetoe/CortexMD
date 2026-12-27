// The plain words GitHub's times, durations and run states are shown in.
import 'package:cortexmd/src/ui/github/github_words.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final now = DateTime.utc(2026, 12, 14, 12);

  group('agoWords', () {
    test('says just now under a minute', () {
      expect(agoWords('2026-12-14T11:59:30Z', now), 'just now');
    });

    test('counts minutes, hours and days', () {
      expect(agoWords('2026-12-14T11:59:00Z', now), '1 minute ago');
      expect(agoWords('2026-12-14T11:15:00Z', now), '45 minutes ago');
      expect(agoWords('2026-12-14T11:00:00Z', now), '1 hour ago');
      expect(agoWords('2026-12-14T00:00:00Z', now), '12 hours ago');
      expect(agoWords('2026-12-13T12:00:00Z', now), '1 day ago');
      expect(agoWords('2026-12-04T12:00:00Z', now), '10 days ago');
    });

    test('goes on to weeks, months and years', () {
      expect(agoWords('2026-11-30T12:00:00Z', now), '2 weeks ago');
      expect(agoWords('2026-09-14T12:00:00Z', now), '3 months ago');
      expect(agoWords('2024-12-14T12:00:00Z', now), '2 years ago');
    });

    test('a time ahead of now is just now, and one that doesn’t read is given as it came', () {
      expect(agoWords('2026-12-14T13:00:00Z', now), 'just now');
      expect(agoWords('not a time', now), 'not a time');
    });
  });

  group('durationWords', () {
    test('seconds, minutes and hours', () {
      expect(durationWords(0), '0 s');
      expect(durationWords(45), '45 s');
      expect(durationWords(60), '1 min');
      expect(durationWords(125), '2 min 5 s');
      expect(durationWords(3600), '1 h');
      expect(durationWords(3725), '1 h 2 min');
    });
  });

  group('runStateWords', () {
    test('says how a finished run ended', () {
      expect(runStateWords('completed', 'success'), 'Succeeded');
      expect(runStateWords('completed', 'failure'), 'Failed');
      expect(runStateWords('completed', 'cancelled'), 'Cancelled');
      expect(runStateWords('completed', 'timed_out'), 'Timed out');
      expect(runStateWords('completed', 'skipped'), 'Skipped');
      expect(runStateWords('completed', 'action_required'), 'Action required');
      expect(runStateWords('completed', 'neutral'), 'Neutral');
    });

    test('says where a run that hasn’t ended is', () {
      expect(runStateWords('in_progress', null), 'Running');
      expect(runStateWords('queued', null), 'Queued');
      expect(runStateWords('waiting', null), 'Waiting');
    });
  });

  test('pullUrl is the pull request’s page on github.com', () {
    expect(pullUrl('octo/notes#21'), 'https://github.com/octo/notes/pull/21');
  });
}
