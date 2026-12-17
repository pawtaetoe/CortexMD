// The Code tab's Releases & tags (Phase D), read only: the releases with their notes and
// downloads, then the tags. Assets and releases open on github.com.
import 'package:flutter/material.dart';

import '../../rust/api/github_code.dart';
import '../../state/workspace.dart';
import '../layout.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'code_parts.dart';
import 'diff_view.dart' show diffMono;
import 'github_words.dart';
import 'markdown_text.dart';
import 'status_chip.dart';

class ReleasesView extends StatelessWidget {
  const ReleasesView({super.key, required this.workspace, required this.repo});

  final Workspace workspace;
  final String repo;

  @override
  Widget build(BuildContext context) => Loaded<(List<ReleaseInfo>, List<TagInfo>)>(
    key: ValueKey(repo),
    load: () async {
      final github = workspace.backend.github;
      final read = await Future.wait([github.releases(repo), github.tags(repo)]);
      return (read[0] as List<ReleaseInfo>, read[1] as List<TagInfo>);
    },
    reading: 'Reading releases and tags',
    builder: (context, read) {
      final (releases, tags) = read;
      final palette = Palette.of(context);
      final heading = TextStyle(
        fontSize: Font.heading,
        fontWeight: FontWeight.w600,
        color: palette.text,
      );
      final none = TextStyle(fontSize: Font.ui, color: palette.muted);
      return ListView(
        padding: const EdgeInsets.only(bottom: viewBottomRoom),
        children: [
          Semantics(header: true, child: Text('Releases', style: heading)),
          const SizedBox(height: Space.sm),
          if (releases.isEmpty) Text('No releases yet.', style: none),
          for (final release in releases) _ReleaseCard(workspace: workspace, release: release),
          const SizedBox(height: Space.lg),
          Semantics(header: true, child: Text('Tags', style: heading)),
          const SizedBox(height: Space.sm),
          if (tags.isEmpty) Text('No tags yet.', style: none),
          for (final tag in tags) _TagRow(tag: tag),
        ],
      );
    },
  );
}

class _ReleaseCard extends StatelessWidget {
  const _ReleaseCard({required this.workspace, required this.release});

  final Workspace workspace;
  final ReleaseInfo release;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final published = release.publishedAt;
    return Container(
      margin: const EdgeInsets.only(bottom: Space.md),
      padding: const EdgeInsets.all(Space.lg),
      decoration: BoxDecoration(
        color: palette.raised,
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Semantics(
        container: true,
        label: 'Release ${release.name}',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Wrap(
              spacing: Space.sm,
              runSpacing: Space.xs,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Pressable(
                  label: 'Open ${release.name} on GitHub',
                  onPressed: () => workspace.openOnGitHub(release.url),
                  child: Text(
                    release.name,
                    style: TextStyle(
                      fontSize: Font.heading,
                      fontWeight: FontWeight.w600,
                      color: palette.text,
                    ),
                  ),
                ),
                StatusChip(icon: Icons.sell_outlined, text: release.tag),
                if (release.draft)
                  const StatusChip(
                    icon: Icons.edit_outlined,
                    text: 'Draft',
                    tone: ChipTone.waiting,
                  ),
                if (release.prerelease)
                  const StatusChip(
                    icon: Icons.science_outlined,
                    text: 'Pre-release',
                    tone: ChipTone.waiting,
                  ),
                if (published != null)
                  Text(
                    agoWords(published, DateTime.now()),
                    style: TextStyle(fontSize: Font.small, color: palette.muted),
                  ),
              ],
            ),
            if (release.notes.trim().isNotEmpty) ...[
              const SizedBox(height: Space.md),
              MarkdownText(workspace: workspace, markdown: release.notes),
            ],
            if (release.assets.isNotEmpty) ...[
              const SizedBox(height: Space.md),
              for (final asset in release.assets)
                Pressable(
                  label: 'Download ${asset.name}, ${sizeWords(asset.size)}',
                  onPressed: () => workspace.openOnGitHub(asset.url),
                  child: Row(
                    children: [
                      Icon(Icons.download_outlined, size: 16, color: palette.accentText),
                      const SizedBox(width: Space.sm),
                      Expanded(
                        child: ExcludeSemantics(
                          child: Text(
                            asset.name,
                            style: TextStyle(fontSize: Font.ui, color: palette.accentText),
                          ),
                        ),
                      ),
                      ExcludeSemantics(
                        child: Text(
                          sizeWords(asset.size),
                          style: TextStyle(fontSize: Font.small, color: palette.muted),
                        ),
                      ),
                    ],
                  ),
                ),
            ],
          ],
        ),
      ),
    );
  }
}

class _TagRow extends StatelessWidget {
  const _TagRow({required this.tag});

  final TagInfo tag;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final date = tag.date;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.xs),
      child: Semantics(
        container: true,
        label: 'Tag ${tag.name}',
        child: Row(
          children: [
            ExcludeSemantics(child: Icon(Icons.sell_outlined, size: 16, color: palette.muted)),
            const SizedBox(width: Space.sm),
            Expanded(
              child: ExcludeSemantics(
                child: Text(
                  tag.name,
                  style: TextStyle(fontSize: Font.ui, color: palette.text),
                ),
              ),
            ),
            ExcludeSemantics(
              child: Text(
                shortSha(tag.sha),
                style: diffMono(palette, colour: palette.muted, size: Font.small),
              ),
            ),
            if (date != null) ...[
              const SizedBox(width: Space.md),
              ExcludeSemantics(
                child: Text(
                  agoWords(date, DateTime.now()),
                  style: TextStyle(fontSize: Font.small, color: palette.muted),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}
