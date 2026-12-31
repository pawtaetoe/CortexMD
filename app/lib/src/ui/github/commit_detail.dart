// One commit (Phase D): its message, who made it and when, and the files it changed as a diff.
import 'package:flutter/material.dart';

import '../../rust/api/github_code.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'code_parts.dart';
import 'diff_view.dart';
import 'github_words.dart';

class CommitDetailView extends StatelessWidget {
  const CommitDetailView({
    super.key,
    required this.workspace,
    required this.repo,
    required this.sha,
    required this.onBack,
  });

  final Workspace workspace;
  final String repo;
  final String sha;
  final VoidCallback onBack;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Align(
          alignment: Alignment.centerLeft,
          child: Pressable(
            label: 'Back to commits',
            onPressed: onBack,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(AppIcons.back, size: 16, color: palette.muted),
                const SizedBox(width: Space.xs),
                Text(
                  'Commits',
                  style: TextStyle(fontSize: Font.uiFor(context), color: palette.muted),
                ),
              ],
            ),
          ),
        ),
        Expanded(
          child: Loaded<CommitDetail>(
            key: ValueKey('$repo@$sha'),
            load: () => workspace.backend.github.commit(repo, sha),
            reading: 'Reading the commit',
            builder: (context, detail) => Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _Header(workspace: workspace, detail: detail),
                const SizedBox(height: Space.md),
                Expanded(
                  child: DiffView(workspace: workspace, files: detail.files),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class _Header extends StatelessWidget {
  const _Header({required this.workspace, required this.detail});

  final Workspace workspace;
  final CommitDetail detail;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final info = detail.info;
    final body = info.message.startsWith(info.title)
        ? info.message.substring(info.title.length).trim()
        : info.message;
    final meta = TextStyle(fontSize: Font.small, color: palette.muted);
    return ConstrainedBox(
      // A long message scrolls here rather than pushing the diff away.
      constraints: const BoxConstraints(maxHeight: 220),
      child: SingleChildScrollView(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Semantics(
              header: true,
              child: Text(
                info.title,
                style: TextStyle(
                  fontSize: Font.heading,
                  fontWeight: FontWeight.w600,
                  color: palette.text,
                ),
              ),
            ),
            if (body.isNotEmpty) ...[
              const SizedBox(height: Space.sm),
              SelectableText(
                body,
                style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text),
              ),
            ],
            const SizedBox(height: Space.sm),
            Wrap(
              spacing: Space.md,
              runSpacing: Space.xs,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Text(
                  '${info.author ?? 'Someone'} committed '
                  '${agoWords(info.authoredAt, DateTime.now())}',
                  style: meta,
                ),
                Text(shortSha(info.sha), style: diffMono(palette, colour: palette.muted)),
                Text('+${detail.additions} −${detail.deletions}', style: meta),
                LabelButton('View on GitHub', onPressed: () => workspace.openOnGitHub(info.url)),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
