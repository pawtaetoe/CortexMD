// What a section's GitHub views share (space-repos plan): the repositories the section links,
// the repository filter, and the words for having nothing to show yet. Pull requests, Branches
// and CI runs are each a `SectionList` over it, so a filter or a link change redraws the
// listing alone.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/github_calls.dart';
import '../rust/api/app.dart';

// Why a view can't show anything yet.
class ScopeSetup {
  const ScopeSetup(this.words, {this.inSettings = false});

  final String words;
  // Whether Settings is where to fix it.
  final bool inSettings;
}

class SectionScope {
  SectionScope(this._github, this._linked, {this.what = 'issues', this.single = false});

  final GitHubCalls _github;
  // The section's links as the workspace knows them now.
  final List<String> Function() _linked;
  // What the token brings in, for "Add a GitHub token … to bring in issues."
  final String what;
  // Reads one repository at a time, so the filter always names one.
  final bool single;
  // The section's repositories as the view last opened.
  final repos = ValueNotifier<List<String>>(const []);
  // The repository filter; null reads every repository of the section.
  final repo = ValueNotifier<String?>(null);
  var opened = false;

  // The repositories a read covers: the filter's one, else all of the section's.
  List<String> get reads => switch (repo.value) {
    final chosen? => [chosen],
    null => repos.value,
  };

  // What an empty list says it covers: the one repository, or all of them.
  String get covered => switch (reads) {
    [final only] => only,
    _ => 'these repositories',
  };

  // Reads the section's repositories; the reason there is nothing to read, if any. Throws when
  // the settings can't be read.
  Future<ScopeSetup?> open() async {
    final settings = await _github.settings();
    opened = true;
    final linked = _linked();
    if (!listEquals(linked, repos.value)) repos.value = linked;
    if (!linked.contains(repo.value)) repo.value = single ? linked.firstOrNull : null;
    if (settings.token == 'none') {
      return ScopeSetup(
        'Add a GitHub token in Settings → Advanced to bring in $what.',
        inSettings: true,
      );
    }
    if (linked.isEmpty) {
      return const ScopeSetup(
        'No repositories are linked here. Link one from this section’s ⋯ menu.',
      );
    }
    return null;
  }

  // Whether the section's links changed since the view last opened.
  bool get linksStale => opened && !listEquals(_linked(), repos.value);

  // Filters to one repository, or null for all of them; false when nothing changed.
  bool choose(String? chosen) {
    if (chosen == repo.value) return false;
    repo.value = chosen;
    return true;
  }
}

// What a section's list shows.
@immutable
sealed class Shown<T> {
  const Shown();
}

class ShownReading<T> extends Shown<T> {
  const ShownReading();
}

class ShownSetup<T> extends Shown<T> {
  const ShownSetup(this.words, {this.inSettings = false});

  final String words;
  final bool inSettings;
}

class ShownFailed<T> extends Shown<T> {
  const ShownFailed(this.words);

  final String words;
}

class ShownReady<T> extends Shown<T> {
  const ShownReady(this.items);

  final List<T> items;
}

// One section's list of `T`, read for the repositories in scope. A newer read wins.
abstract class SectionList<T> {
  SectionList(
    this.github,
    this.section,
    List<String> Function() linked, {
    required String what,
    this.offlineWords,
    bool single = false,
  }) : scope = SectionScope(github, linked, what: what, single: single);

  final GitHubCalls github;
  // `local` or `space:<slug>`.
  final String section;
  final SectionScope scope;
  // What a read says when GitHub can't be reached; null to say what the failure said.
  final String? offlineWords;
  final shown = ValueNotifier<Shown<T>>(const ShownReading());
  var _reading = 0;

  // The items of `repos`; throws what the read failed with.
  Future<List<T>> read(List<String> repos);

  // The repository filter changed, before the list reads again.
  void filterChanged() {}

  Future<void> open() async {
    final ScopeSetup? setup;
    try {
      setup = await scope.open();
    } on Object catch (error) {
      shown.value = ShownFailed('Couldn’t read the GitHub settings. ${failureWords(error)}');
      return;
    }
    if (setup != null) {
      shown.value = ShownSetup(setup.words, inSettings: setup.inSettings);
      return;
    }
    await reload();
  }

  // Reads for the filters now; the old list stays until the new one arrives.
  Future<void> reload() async {
    final repos = scope.reads;
    if (!scope.opened || repos.isEmpty) return;
    final reading = ++_reading;
    try {
      final items = await read(repos);
      if (reading == _reading) shown.value = ShownReady(items);
    } on Object catch (error) {
      if (reading == _reading) shown.value = ShownFailed(_failure(error));
    }
  }

  // The Refresh button: reads again, and a mirrored list sends queued edits and refreshes first.
  Future<void> refresh() => reload();

  // Try again: the skeleton shows while it reads.
  Future<void> retry() {
    shown.value = const ShownReading();
    return reload();
  }

  String _failure(Object error) {
    final offline = error is BridgeError && error.code == 'SERVER_OFFLINE';
    return (offline ? offlineWords : null) ?? failureWords(error);
  }

  void chooseRepo(String? chosen) {
    if (!scope.choose(chosen)) return;
    filterChanged();
    shown.value = const ShownReading();
    reload();
  }

  // The section's links changed: a view that has been open reads its repositories again.
  void linksChanged() {
    if (scope.linksStale) open();
  }

  // The token changed: a view that has been open reads again.
  void tokenChanged() {
    if (scope.opened) open();
  }
}
