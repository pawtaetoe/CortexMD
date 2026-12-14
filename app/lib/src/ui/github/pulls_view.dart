// A section's Pull requests (space-repos plan, Phase C): those of its repositories as this
// device's mirror holds them, filtered by open, closed or merged, with the open one beside the
// list. Merging and reviewing stay on github.com. Each part listens only to what it shows.
import 'package:flutter/material.dart';

import '../../rust/api/github_pulls.dart';
import '../../state/pulls_state.dart';
import '../../state/workspace.dart';
import '../choice_strip.dart';
import 'pull_detail.dart';
import 'pull_parts.dart';
import 'section_parts.dart';

class PullsView extends StatefulWidget {
  const PullsView({super.key, required this.workspace, required this.section});

  final Workspace workspace;
  // The section whose repositories it shows: `local` or `space:<slug>`.
  final String section;

  @override
  State<PullsView> createState() => _PullsViewState();
}

class _PullsViewState extends State<PullsView> {
  late final PullsState _pulls = widget.workspace.pullsOf(widget.section);

  @override
  void initState() {
    super.initState();
    _pulls.open();
  }

  String _emptyWords() => 'No ${_pulls.state.value} pull requests in ${_pulls.scope.covered}.';

  @override
  Widget build(BuildContext context) {
    final listing = SectionListing<PullSummary>(
      workspace: widget.workspace,
      list: _pulls,
      reading: 'Reading pull requests',
      empty: _emptyWords,
      emptyIcon: Icons.call_split,
      row: (context, pull) =>
          PullRow(pulls: _pulls, pull: pull, showRepo: _pulls.scope.repos.value.length >= 2),
    );
    return SectionFrame(
      title: 'Pull requests',
      filter: RepoFilter(scope: _pulls.scope, onChoose: _pulls.chooseRepo),
      actions: [RefreshButton(refresh: _pulls.refresh)],
      options: Align(
        alignment: Alignment.centerLeft,
        child: ValueListenableBuilder<String>(
          valueListenable: _pulls.state,
          builder: (context, state, _) => ChoiceStrip<String>(
            label: 'Which pull requests',
            values: const ['open', 'closed', 'merged'],
            nameOf: (each) => switch (each) {
              'open' => 'Open',
              'closed' => 'Closed',
              _ => 'Merged',
            },
            chosen: state,
            onChosen: _pulls.showState,
          ),
        ),
      ),
      body: ListWithDetail(
        selected: _pulls.selected,
        list: listing,
        detail: (selected) => PullDetailPane(
          key: ValueKey(selected),
          workspace: widget.workspace,
          pulls: _pulls,
          pull: selected,
        ),
      ),
    );
  }
}
