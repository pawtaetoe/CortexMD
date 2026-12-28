part of 'sidebar.dart';

// The sections in one lazy scrolling list; a group heading leads the shared pages and the
// spaces.
class _Trees extends StatelessWidget {
  const _Trees({required this.workspace, required this.onOpen, required this.touch});

  final Workspace workspace;
  final PageOpener onOpen;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final sidebar = workspace.sidebar;
    return ValueListenableBuilder<TreesStatus>(
      valueListenable: sidebar.status,
      builder: (context, status, _) => switch (status) {
        TreesStatus.loading => const _TreeSkeleton(),
        TreesStatus.failed => _TreeFailed(words: sidebar.failure, onRetry: workspace.refreshTrees),
        TreesStatus.ready => ValueListenableBuilder<List<Section>>(
          valueListenable: sidebar.sections,
          builder: (context, sections, _) {
            final serverOpen = sections.any((section) => section.kind == SideKind.server);
            final firstShared = sections.indexWhere((section) => section.kind == SideKind.shared);
            final firstSpace = sections.indexWhere((section) => section.kind == SideKind.space);
            final local = sections.indexWhere((section) => section.kind == SideKind.local);
            return FocusArea(
              child: CustomScrollView(
                slivers: [
                  PinnedSection(workspace: workspace, onOpen: onOpen, touch: touch),
                  for (final (at, section) in sections.indexed) ...[
                    if (at == firstShared)
                      const SliverToBoxAdapter(child: GroupHeading('Shared with me')),
                    if (at == firstSpace || (at == local && serverOpen && firstSpace < 0)) ...[
                      SliverToBoxAdapter(
                        child: GroupHeading(
                          'Spaces',
                          trailing: Builder(
                            builder: (button) => Pressable(
                              onPressed: () => showNewSpace(button, workspace),
                              label: 'New space',
                              padding: const EdgeInsets.all(Space.xs),
                              child: Icon(Icons.add, size: 14, color: Palette.of(context).muted),
                            ),
                          ),
                        ),
                      ),
                      if (firstSpace < 0) const SliverToBoxAdapter(child: _NoSpaces()),
                    ],
                    SliverToBoxAdapter(
                      child: sections.length > 1
                          ? SectionHeading(workspace: workspace, section: section)
                          : PagesHeading(workspace: workspace, section: section),
                    ),
                    GitHubGroup(
                      key: ValueKey('github:${section.id}'),
                      workspace: workspace,
                      section: section,
                      touch: touch,
                    ),
                    SideSection(
                      workspace: workspace,
                      section: section,
                      onOpen: onOpen,
                      touch: touch,
                    ),
                  ],
                  // With one side, the room below its pages takes a page back to the top level.
                  if (sections.length == 1)
                    SliverFillRemaining(
                      hasScrollBody: false,
                      child: TopLevelDrop(
                        workspace: workspace,
                        section: sections.single,
                        builder: (context, over) => Container(
                          constraints: BoxConstraints(
                            minHeight: rowExtentOf(context, touch: touch),
                          ),
                          decoration: BoxDecoration(
                            borderRadius: BorderRadius.circular(Space.radiusSm),
                            border: Border.all(
                              color: over
                                  ? Palette.of(context).focus
                                  : Palette.of(context).focus.withAlpha(0),
                            ),
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            );
          },
        ),
      },
    );
  }
}

class _NoSpaces extends StatelessWidget {
  const _NoSpaces();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(Space.sm, 0, Space.sm, Space.sm),
      child: Text(
        'Spaces hold pages you work on with others.',
        style: TextStyle(fontSize: Font.small, color: palette.muted),
      ),
    );
  }
}

// Static bars where rows will be, with no pulse (docs/03 §4).
class _TreeSkeleton extends StatelessWidget {
  const _TreeSkeleton();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: 'Loading pages',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final width in const [0.7, 0.5, 0.8, 0.6, 0.45])
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 7),
              child: FractionallySizedBox(
                widthFactor: width,
                child: Container(
                  height: 14,
                  decoration: BoxDecoration(
                    color: palette.border,
                    borderRadius: BorderRadius.circular(4),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _TreeFailed extends StatelessWidget {
  const _TreeFailed({required this.words, required this.onRetry});

  final String words;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return SingleChildScrollView(
      padding: const EdgeInsets.all(Space.sm),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Couldn’t list your pages. $words',
            style: TextStyle(fontSize: Font.ui, color: palette.error),
          ),
          const SizedBox(height: Space.sm),
          Pressable(
            onPressed: onRetry,
            child: Text(
              'Try again',
              style: TextStyle(fontSize: Font.ui, color: palette.link),
            ),
          ),
        ],
      ),
    );
  }
}
