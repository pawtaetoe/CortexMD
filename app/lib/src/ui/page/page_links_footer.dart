// The foot of a page (docs/03 §4): Linked from, the pages linking here with the line that
// links. Read when it first shows, and nothing where no page links here.
import 'package:flutter/material.dart';

import '../../rust/api/page_links.dart';
import '../../state/page_links.dart';
import '../kit/tokens.dart';
import 'page_foot_parts.dart';

class PageLinksFooter extends StatefulWidget {
  const PageLinksFooter({super.key, required this.links, this.onOpenPage});

  final PageLinks links;
  final void Function(String path, String title)? onOpenPage;

  @override
  State<PageLinksFooter> createState() => _PageLinksFooterState();
}

class _PageLinksFooterState extends State<PageLinksFooter> {
  @override
  void initState() {
    super.initState();
    widget.links.load();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<PageLinksView>(
      valueListenable: widget.links.view,
      builder: (context, view, _) {
        final failure = view.failure;
        final empty = view.linking.isEmpty;
        // Nothing shows while reading, nor when no page links here.
        if (failure == null && (view.loading || empty)) return const SizedBox.shrink();
        return Padding(
          padding: const EdgeInsets.only(top: Space.xl, bottom: Space.xxl),
          child: failure != null && empty
              ? FootFailed(
                  words: 'Couldn’t find the pages linking here. $failure',
                  onRetry: widget.links.load,
                )
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Divider(height: 1, thickness: 1, color: palette.border),
                    const SizedBox(height: Space.lg),
                    FootHeading(title: 'Linked from', count: view.linking.length),
                    for (final page in view.linking)
                      _LinkingRow(page: page, onOpen: widget.onOpenPage),
                  ],
                ),
        );
      },
    );
  }
}

class _LinkingRow extends StatelessWidget {
  const _LinkingRow({required this.page, required this.onOpen});

  final LinkingPage page;
  final void Function(String path, String title)? onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          FootPageTitle(path: page.path, title: page.title, onOpen: onOpen),
          if (page.snippet.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(left: Space.xl, top: Space.xxs),
              child: Text(
                page.snippet,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
              ),
            ),
        ],
      ),
    );
  }
}
