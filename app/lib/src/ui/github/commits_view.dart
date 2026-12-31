// The Code tab's Commits (Phase D): one branch's commits, newest first, 30 a page with "Load
// more", and a commit opening in place of the list. Read live.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github_code.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../settings/settings_parts.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'code_parts.dart';
import 'commit_detail.dart';
import 'diff_view.dart' show diffMono;
import 'github_words.dart';

class CommitsView extends StatefulWidget {
  const CommitsView({super.key, required this.workspace, required this.repo, required this.branch});

  final Workspace workspace;
  final String repo;
  final String branch;

  @override
  State<CommitsView> createState() => _CommitsViewState();
}

class _CommitsViewState extends State<CommitsView> {
  // Null while the first page reads.
  List<CommitInfo>? _commits;
  var _page = 0;
  var _more = false;
  var _reading = false;
  String? _failure;
  // The commit open in place of the list.
  String? _open;

  @override
  void initState() {
    super.initState();
    _next();
  }

  Future<void> _next() async {
    setState(() {
      _reading = true;
      _failure = null;
    });
    try {
      final page = await widget.workspace.backend.github.commits(
        widget.repo,
        widget.branch,
        _page + 1,
      );
      if (!mounted) return;
      setState(() {
        _page++;
        _commits = [...?_commits, ...page.commits];
        _more = page.more;
      });
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    } finally {
      if (mounted) setState(() => _reading = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final open = _open;
    return AnimatedSwitcher(
      duration: Motion.switchFor(context),
      child: open != null
          ? CommitDetailView(
              key: ValueKey(open),
              workspace: widget.workspace,
              repo: widget.repo,
              sha: open,
              onBack: () => setState(() => _open = null),
            )
          : KeyedSubtree(key: const ValueKey('list'), child: _list(context)),
    );
  }

  Widget _list(BuildContext context) {
    final commits = _commits;
    if (commits == null) {
      return _failure == null
          ? const Skeleton(label: 'Reading commits')
          : FailureRetry(_failure!, onRetry: _next);
    }
    if (commits.isEmpty) {
      return Text(
        'No commits on ${widget.branch}.',
        style: TextStyle(fontSize: Font.ui, color: Palette.of(context).muted),
      );
    }
    return ListView.builder(
      padding: const EdgeInsets.only(bottom: viewBottomRoom),
      itemCount: commits.length + (_more || _failure != null ? 1 : 0),
      itemBuilder: (context, at) {
        if (at < commits.length) {
          return _CommitRow(
            commit: commits[at],
            onOpen: () => setState(() => _open = commits[at].sha),
          );
        }
        return Padding(
          padding: const EdgeInsets.symmetric(vertical: Space.md),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (_failure != null) FailureLine(_failure!),
              const SizedBox(height: Space.sm),
              Align(
                alignment: Alignment.centerLeft,
                child: LabelButton('Load more', busy: _reading, onPressed: _next),
              ),
            ],
          ),
        );
      },
    );
  }
}

class _CommitRow extends StatelessWidget {
  const _CommitRow({required this.commit, required this.onOpen});

  final CommitInfo commit;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.xxs),
      child: Pressable(
        label: 'Commit ${commit.title}',
        onPressed: onOpen,
        padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.snug),
        child: Row(
          children: [
            Icon(AppIcons.commit, size: 16, color: palette.muted),
            const SizedBox(width: Space.sm),
            Expanded(
              child: ExcludeSemantics(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      commit.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: Font.uiFor(context) + 1,
                        fontWeight: FontWeight.w500,
                        color: palette.text,
                      ),
                    ),
                    const SizedBox(height: Space.xxs),
                    Text(
                      '${commit.author ?? 'Someone'}, '
                      '${agoWords(commit.authoredAt, DateTime.now())}',
                      style: TextStyle(fontSize: Font.small, color: palette.muted),
                    ),
                  ],
                ),
              ),
            ),
            const SizedBox(width: Space.sm),
            ExcludeSemantics(
              child: Text(
                shortSha(commit.sha),
                style: diffMono(palette, colour: palette.muted, size: Font.small),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
