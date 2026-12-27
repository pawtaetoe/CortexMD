// What the GitHub views say about times, runs and pull requests, in plain words.

// How long before `now` `iso` was: "5 minutes ago", "3 days ago". A time that doesn't read is
// given as it came.
String agoWords(String iso, DateTime now) {
  final at = DateTime.tryParse(iso);
  if (at == null) return iso;
  final gap = now.difference(at);
  String count(int n, String unit) => '$n $unit${n == 1 ? '' : 's'} ago';
  if (gap.inMinutes < 1) return 'just now';
  if (gap.inHours < 1) return count(gap.inMinutes, 'minute');
  if (gap.inDays < 1) return count(gap.inHours, 'hour');
  if (gap.inDays < 14) return count(gap.inDays, 'day');
  if (gap.inDays < 60) return count(gap.inDays ~/ 7, 'week');
  if (gap.inDays < 730) return count(gap.inDays ~/ 30, 'month');
  return count(gap.inDays ~/ 365, 'year');
}

// "45 s", "2 min 5 s" or "1 h 5 min", leaving out a unit that is nothing.
String durationWords(int secs) {
  if (secs < 60) return '$secs s';
  final minutes = secs ~/ 60;
  if (minutes < 60) return secs % 60 == 0 ? '$minutes min' : '$minutes min ${secs % 60} s';
  final hours = minutes ~/ 60;
  return minutes % 60 == 0 ? '$hours h' : '$hours h ${minutes % 60} min';
}

// How a CI run ended or is going, in a word.
String runStateWords(String? status, String? conclusion) => switch ((status, conclusion)) {
  (_, 'success') => 'Succeeded',
  (_, 'failure') => 'Failed',
  (_, 'cancelled') => 'Cancelled',
  (_, final String other) => _sentence(other),
  ('in_progress', _) => 'Running',
  ('queued', _) => 'Queued',
  _ => 'Waiting',
};

// GitHub's `timed_out` as "Timed out".
String _sentence(String code) =>
    code.isEmpty ? code : '${code[0].toUpperCase()}${code.substring(1).replaceAll('_', ' ')}';

// The page of a pull request (`owner/name#7`) on github.com.
String pullUrl(String pull) {
  final at = pull.lastIndexOf('#');
  return 'https://github.com/${pull.substring(0, at)}/pull/${pull.substring(at + 1)}';
}
