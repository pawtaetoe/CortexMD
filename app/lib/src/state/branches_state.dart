// A section's Branches (space-repos plan, Phase C): one repository's branches read live from
// GitHub each time, never mirrored, each linked to its open pull request when it has one.
import 'package:flutter/foundation.dart';

import '../core/github_calls.dart';
import '../rust/api/github_live.dart';
import '../rust/api/github_pulls.dart';
import 'section_scope.dart';

class BranchesState extends SectionList<BranchInfo> {
  BranchesState(super.github, super.section, super.linked)
    : super(what: 'branches', offlineWords: 'Branches need a connection.', single: true);

  // The repository's open pull requests by head branch.
  final openPulls = ValueNotifier<Map<String, PullSummary>>(const {});

  @override
  Future<List<BranchInfo>> read(List<String> repos) async {
    final repo = repos.single;
    // The links are a bonus: a failure to read them leaves the branches as they are.
    final pulls = github
        .pulls([repo], 'open')
        .then(
          (listed) => {
            for (final pull in listed)
              if (issueRepo(pull.pull) == repo) pull.head: pull,
          },
          onError: (Object _) => const <String, PullSummary>{},
        );
    final branches = await github.branches(repo);
    openPulls.value = await pulls;
    return branches;
  }
}
