// A section's CI runs (space-repos plan, Phase C): the latest runs of all its repositories read
// live from GitHub with the work token, newest first.
import '../rust/api/github_live.dart';
import 'section_scope.dart';

class RunsState extends SectionList<RunInfo> {
  RunsState(super.github, super.section, super.linked)
    : super(what: 'CI runs', offlineWords: 'CI runs need a connection.');

  @override
  Future<List<RunInfo>> read(List<String> repos) => github.runs(repos);
}
