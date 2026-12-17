// A section's Code tab (Phase D): one tab with a strip of Files, Commits, Branches and
// Releases & tags, as a repository's code page on github.com has. The repository filter and
// the branch picker are shared by the items that read a branch. Branches is the section's
// existing Branches view; open tabs of it come back as this tab with its item chosen.
import 'package:flutter/material.dart';

import '../../state/code_state.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../kit/choice_strip.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../kit/tokens.dart';
import 'branches_view.dart';
import 'code_parts.dart';
import 'commits_view.dart';
import 'files_view.dart';
import 'releases_view.dart';
import 'section_parts.dart';

class CodeView extends StatefulWidget {
  const CodeView({super.key, required this.workspace, required this.section, required this.item});

  final Workspace workspace;
  // `local` or `space:<slug>`.
  final String section;
  // The strip's choice the tab was opened at.
  final CodeItem item;

  @override
  State<CodeView> createState() => _CodeViewState();
}

class _CodeViewState extends State<CodeView> {
  late final CodeState _code = widget.workspace.codeOf(widget.section);

  @override
  void initState() {
    super.initState();
    _code.adopt(widget.item);
    // Branches reads for itself.
    if (_code.item.value != CodeItem.branches) _code.branches.open();
  }

  @override
  void didUpdateWidget(CodeView old) {
    super.didUpdateWidget(old);
    if (old.item != widget.item) _code.item.value = widget.item;
  }

  @override
  Widget build(BuildContext context) {
    final side = viewSide(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: EdgeInsets.fromLTRB(side, Space.xl, side, 0),
          child: Align(
            alignment: Alignment.centerLeft,
            child: ValueListenableBuilder<CodeItem>(
              valueListenable: _code.item,
              builder: (context, item, _) => SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: ChoiceStrip<CodeItem>(
                  label: 'Code',
                  values: CodeItem.values,
                  nameOf: (each) => each.label,
                  chosen: item,
                  onChosen: (each) => widget.workspace.openCode(widget.section, each),
                ),
              ),
            ),
          ),
        ),
        Expanded(
          child: ValueListenableBuilder<CodeItem>(
            valueListenable: _code.item,
            builder: (context, item, _) => AnimatedSwitcher(
              duration: Motion.switchFor(context),
              switchInCurve: Motion.curve,
              switchOutCurve: Motion.curve,
              child: KeyedSubtree(key: ValueKey(item), child: _item(item)),
            ),
          ),
        ),
      ],
    );
  }

  Widget _item(CodeItem item) {
    final workspace = widget.workspace;
    final branches = _code.branches;
    // Branches keeps its own heading, filter and actions.
    if (item == CodeItem.branches) {
      return BranchesView(workspace: workspace, section: widget.section);
    }
    final reads = item != CodeItem.releases;
    return SectionFrame(
      title: item.label,
      filter: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Flexible(
            child: RepoFilter(
              scope: branches.scope,
              onChoose: branches.chooseRepo,
              allowAll: false,
            ),
          ),
          if (reads) ...[
            const SizedBox(width: Space.md),
            Flexible(child: BranchPicker(code: _code)),
          ],
        ],
      ),
      actions: [RefreshButton(refresh: _code.refresh)],
      body: CodeGate(
        workspace: workspace,
        code: _code,
        builder: (context, repo, branch) => switch (item) {
          CodeItem.files => FilesView(workspace: workspace, repo: repo, branch: branch),
          CodeItem.commits => CommitsView(workspace: workspace, repo: repo, branch: branch),
          _ => ReleasesView(workspace: workspace, repo: repo),
        },
      ),
    );
  }
}
