// A pull request's Files changed tab (Phase D): the diff with its line comments, and the
// review bar over it. The tab fills the room it is given; the diff scrolls inside it.
import 'package:flutter/material.dart';

import '../../state/review_state.dart';
import '../../state/workspace.dart';
import '../kit/scroll_away_header.dart';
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

  @override
  Widget build(BuildContext context) =>
      _FilesBody(key: ValueKey(pull), workspace: workspace, pull: pull, headSha: headSha);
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
  late final ReviewState _review;

  @override
  void initState() {
    super.initState();
    _review = widget.workspace.reviewOf(widget.pull, widget.headSha);
    _review.headIs(widget.headSha);
  }

  @override
  void didUpdateWidget(_FilesBody old) {
    super.didUpdateWidget(old);
    if (old.headSha != widget.headSha) _review.headIs(widget.headSha);
  }

  @override
  void dispose() {
    widget.workspace.reviewLeft(_review);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ScrollAwayHeader(
      header: Padding(
        padding: const EdgeInsets.only(bottom: Space.md),
        child: ReviewBar(workspace: widget.workspace, review: _review),
      ),
      body: ListenableBuilder(
        listenable: Listenable.merge([_review.files, _review.failure, _review.unplaced]),
        builder: (context, _) {
          final files = _review.files.value;
          final failure = _review.failure.value;
          if (failure != null) return FailureRetry(failure, onRetry: _review.load);
          if (files == null) return const Skeleton(label: 'Reading the changes');
          if (files.isEmpty && _review.unplaced.value.isEmpty) {
            return Text(
              'No files changed.',
              style: TextStyle(fontSize: Font.ui, color: palette.muted),
            );
          }
          return DiffView(workspace: widget.workspace, files: files, review: _review);
        },
      ),
    );
  }
}
