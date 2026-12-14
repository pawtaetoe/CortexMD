// Which GitHub repositories each sidebar section links: Local's, kept on this device, and each
// space's, kept on the server for all its members. A section's id is `local` or `space:<slug>`.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/github_calls.dart';
import '../core/repo_admin_calls.dart';
import '../rust/api/spaces.dart';
import 'tabs_state.dart';

class GitHubLinks {
  GitHubLinks(this._github, this._admin, this._spaces, this._relistSpaces);

  final GitHubCalls _github;
  final RepoAdminCalls _admin;
  final ValueListenable<List<SpaceInfo>> _spaces;
  // Reads the space list again, which app-core has already updated.
  final void Function() _relistSpaces;
  // Local's links.
  final localRepos = ValueNotifier<List<String>>(const []);
  // Whether this device has no GitHub token, so a space's issues can't be brought in here.
  final tokenless = ValueNotifier<bool>(false);
  // Whether an admin key is set, which Manage needs.
  final canManage = ValueNotifier<bool>(false);

  // Fires when any section's links, or whether there is a token, may have changed. The spaces
  // list fires on every tree read, so what listens compares what it shows.
  Listenable get changes => Listenable.merge([localRepos, tokenless, canManage, _spaces]);

  // The repositories `section` links, in link order.
  List<String> of(String section) => section == localSection
      ? localRepos.value
      : _spaces.value.where((space) => 'space:${space.slug}' == section).firstOrNull?.repos ??
            const [];

  // Every section that links at least one repository, with its repositories.
  Iterable<(String, List<String>)> get linked sync* {
    if (localRepos.value.isNotEmpty) yield (localSection, localRepos.value);
    for (final space in _spaces.value) {
      if (space.repos.isNotEmpty) yield ('space:${space.slug}', space.repos);
    }
  }

  // Reads Local's links and whether the tokens are set; the space links come with the spaces.
  Future<void> read() async {
    try {
      final settings = await _github.settings();
      if (!listEquals(settings.localRepos, localRepos.value)) {
        localRepos.value = settings.localRepos;
      }
      tokenless.value = settings.token == 'none';
    } on Object catch (error) {
      debugPrint('Couldn’t read the GitHub settings: ${failureWords(error)}');
    }
    try {
      canManage.value = (await _admin.settings()).token != 'none';
    } on Object {
      // Without the admin settings, Manage stays hidden.
      canManage.value = false;
    }
  }

  // Adds `repos` to `section`; throws what the server or the name check says.
  Future<void> link(String section, List<String> repos) async =>
      _linked(section, await _github.linkRepos(section, repos));

  Future<void> unlink(String section, String repo) async =>
      _linked(section, await _github.unlinkRepo(section, repo));

  void _linked(String section, List<String> repos) {
    if (section == localSection) {
      localRepos.value = repos;
    } else {
      _relistSpaces();
    }
  }
}
