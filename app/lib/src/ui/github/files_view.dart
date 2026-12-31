// The Code tab's Files (Phase D): one branch's tree with a file open beside it, or in its
// place where both don't fit. Only the rows that show are built, so a tree of thousands of
// files costs a screenful, and opening a folder rebuilds the list alone.
import 'package:flutter/material.dart';

import '../../state/code_tree_state.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../layout.dart';
import '../kit/app_progress.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../settings/settings_parts.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'file_view.dart';

const _treeWidth = 320.0;
// The least width of a file beside the tree.
const _leastFileEms = 20.0;

class FilesView extends StatefulWidget {
  const FilesView({super.key, required this.workspace, required this.repo, required this.branch});

  final Workspace workspace;
  final String repo;
  final String branch;

  @override
  State<FilesView> createState() => _FilesViewState();
}

class _FilesViewState extends State<FilesView> {
  late final _tree = CodeTreeState(widget.workspace.backend.github, widget.repo, widget.branch);

  @override
  void initState() {
    super.initState();
    _tree.load();
  }

  @override
  Widget build(BuildContext context) {
    final tree = _TreePane(tree: _tree);
    Widget file(String path) =>
        FileView(workspace: widget.workspace, repo: widget.repo, branch: widget.branch, path: path);
    // One at a time on a phone, and where the tree would leave a file too narrow to read.
    Widget shown(BuildContext context, BoxConstraints box, String? selected) {
      final beside = box.maxWidth - _treeWidth - Space.xl;
      if (isPhone(context) || beside < ems(context, _leastFileEms)) {
        return AnimatedSwitcher(
          duration: Motion.switchFor(context),
          child: selected == null
              ? tree
              : Column(
                  key: ValueKey(selected),
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Align(
                      alignment: Alignment.centerLeft,
                      child: Pressable(
                        label: 'Back to files',
                        onPressed: () => _tree.selected.value = null,
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Icon(AppIcons.back, size: 16, color: Palette.of(context).muted),
                            const SizedBox(width: Space.xs),
                            Text(
                              'Files',
                              style: TextStyle(
                                fontSize: Font.uiFor(context),
                                color: Palette.of(context).muted,
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                    Expanded(child: file(selected)),
                  ],
                ),
        );
      }
      final palette = Palette.of(context);
      return Row(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SizedBox(width: _treeWidth, child: tree),
          VerticalDivider(width: Space.xl, color: palette.border),
          Expanded(
            child: selected == null
                ? Align(
                    alignment: Alignment.topLeft,
                    child: Text(
                      'Choose a file to read it.',
                      style: TextStyle(fontSize: Font.ui, color: palette.muted),
                    ),
                  )
                : file(selected),
          ),
        ],
      );
    }

    return LayoutBuilder(
      builder: (context, box) => ValueListenableBuilder<String?>(
        valueListenable: _tree.selected,
        builder: (context, selected, _) => shown(context, box, selected),
      ),
    );
  }
}

class _TreePane extends StatelessWidget {
  const _TreePane({required this.tree});

  final CodeTreeState tree;

  @override
  Widget build(BuildContext context) {
    final extent = isTouch(context) ? touchTarget : Space.rowHeight;
    return ListenableBuilder(
      listenable: Listenable.merge([tree.ready, tree.rows, tree.failure]),
      builder: (context, _) {
        final failure = tree.failure.value;
        if (!tree.ready.value) {
          return failure == null
              ? const Skeleton(label: 'Reading files')
              : FailureRetry(failure, onRetry: tree.load);
        }
        final rows = tree.rows.value;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            // A folder that wouldn't open says why, over the tree as it is.
            if (failure != null) FailureLine(failure),
            Expanded(
              child: ListView.builder(
                padding: const EdgeInsets.only(bottom: viewBottomRoom),
                itemExtent: extent,
                itemCount: rows.length,
                itemBuilder: (context, at) => _TreeRow(tree: tree, row: rows[at]),
              ),
            ),
          ],
        );
      },
    );
  }
}

class _TreeRow extends StatelessWidget {
  const _TreeRow({required this.tree, required this.row});

  final CodeTreeState tree;
  final CodeTreeRow row;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final path = row.entry.path;
    final openable = row.isFolder || row.entry.kind == 'file';
    final icon = switch (row.entry.kind) {
      'dir' => row.open ? AppIcons.folderOpen : AppIcons.folder,
      'symlink' => AppIcons.symlink,
      'submodule' => AppIcons.submodule,
      _ => AppIcons.repoFile,
    };
    return ValueSelector<String?, bool>(
      listenable: tree.selected,
      select: (selected) => selected == path,
      builder: (context, chosen, _) => Padding(
        padding: EdgeInsets.only(left: row.depth * Space.lg),
        child: Pressable(
          selected: chosen,
          label: row.isFolder ? '${row.name}, folder, ${row.open ? 'open' : 'closed'}' : row.name,
          onPressed: !openable
              ? null
              : row.isFolder
              ? () => tree.toggle(path)
              : () => tree.selected.value = path,
          child: Row(
            children: [
              if (row.isFolder)
                Icon(
                  row.open ? AppIcons.expanded : AppIcons.collapsed,
                  size: 16,
                  color: palette.muted,
                )
              else
                const SizedBox(width: 16),
              const SizedBox(width: Space.xs),
              Icon(icon, size: 16, color: palette.muted),
              const SizedBox(width: Space.sm),
              Expanded(
                child: ExcludeSemantics(
                  child: Text(
                    row.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: Font.uiFor(context), color: palette.text),
                  ),
                ),
              ),
              if (row.reading) const AppProgress.spinner(size: 12),
            ],
          ),
        ),
      ),
    );
  }
}
