// A pull request's Files changed tab (Phase D): the diff with its line comments, and the
// review bar over it. The tab fills the room it is given; the diff scrolls inside it.
import 'package:flutter/material.dart';

import '../../state/review_state.dart';
import '../../state/workspace.dart';
import '../settings/settings_parts.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'diff_view.dart';
import 'review_bar.dart';

class PullFilesTab extends StatelessWidget {
  const PullFilesTab({
    super.key,
    required this.workspace,
    required this.pull,
    required this.headSha,
  });

  final Workspace workspace;
  // `owner/repo#12`.
  final String pull;
  // The head the diff is read at, which a single comment is made on.
  final String headSha;

  // A new head is a new diff: the old one's comments and waiting words go with it.
  @override
  Widget build(BuildContext context) => _FilesBody(
    key: ValueKey('$pull@$headSha'),
    workspace: workspace,
    pull: pull,
    headSha: headSha,
  );
}

class _FilesBody extends StatefulWidget {
  const _FilesBody({super.key, required this.workspace, required this.pull, required this.headSha});

  final Workspace workspace;
  final String pull;
  final String headSha;

  @override
  State<_FilesBody> createState() => _FilesBodyState();
}

class _FilesBodyState extends State<_FilesBody> {
  late final _review = ReviewState(
    github: widget.workspace.backend.github,
    pull: widget.pull,
    headSha: widget.headSha,
    sync: widget.workspace.sync.view,
  );

  @override
  void initState() {
    super.initState();
    _review.load();
  }

  @override
  void dispose() {
    _review.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ReviewBar(workspace: widget.workspace, review: _review),
        const SizedBox(height: Space.md),
        Expanded(
          child: ListenableBuilder(
            listenable: Listenable.merge([_review.files, _review.failure]),
            builder: (context, _) {
              final files = _review.files.value;
              final failure = _review.failure.value;
              if (failure != null) return FailureRetry(failure, onRetry: _review.load);
              if (files == null) return const Skeleton(label: 'Reading the changes');
              if (files.isEmpty) {
                return Text(
                  'No files changed.',
                  style: TextStyle(fontSize: Font.ui, color: palette.muted),
                );
              }
              return DiffView(workspace: widget.workspace, files: files, review: _review);
            },
          ),
        ),
      ],
    );
  }
}
