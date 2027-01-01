// The foot of a page (docs/03 §4): Linked from, the pages linking here with the line that
// links, then Pages that mention it, folded at first: the pages naming this one without a link,
// each sentence with the name picked out, Link it on each and Link all over them. Read when it
// first shows.
// A part with no pages doesn't show, and a page with neither shows nothing.
import 'package:flutter/material.dart';

import '../../rust/api/page_links.dart';
import '../../state/page_links.dart';
import '../kit/buttons.dart';
import '../confirm.dart';
import '../kit/motion.dart';
import '../kit/tokens.dart';
import 'page_foot_parts.dart';

class PageLinksFooter extends StatefulWidget {
  const PageLinksFooter({super.key, required this.links, required this.editable, this.onOpenPage});

  final PageLinks links;
  // Whether Link it and Link all show: only where the page's side takes changes.
  final bool editable;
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

  Future<bool> _ask(int pages) => confirm(
    context,
    title: 'Link every mention?',
    body:
        '${pages == 1 ? '1 page' : '$pages pages'} will change: each plain mention of '
        '“${widget.links.title.value}” becomes a link to this page. You can undo it.',
    action: pages == 1 ? 'Link 1 page' : 'Link $pages pages',
  );

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<PageLinksView>(
      valueListenable: widget.links.view,
      builder: (context, view, _) {
        final failure = view.failure;
        final empty = view.linking.isEmpty && view.mentioning.isEmpty;
        // Nothing shows while reading, nor when no page links or names this one.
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
                    if (view.linking.isNotEmpty) ...[
                      FootHeading(title: 'Linked from', count: view.linking.length),
                      for (final page in view.linking)
                        _LinkingRow(page: page, onOpen: widget.onOpenPage),
                    ],
                    if (view.linking.isNotEmpty && view.mentioning.isNotEmpty)
                      const SizedBox(height: Space.xl),
                    if (view.mentioning.isNotEmpty)
                      ValueListenableBuilder<bool>(
                        valueListenable: widget.links.mentionsOpen,
                        builder: (context, open, _) => _mentions(view, open: open),
                      ),
                  ],
                ),
        );
      },
    );
  }

  // Link all shows only with the list, so nobody changes pages they haven't seen named.
  Widget _mentions(PageLinksView view, {required bool open}) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      FootFoldHeading(
        title: 'Pages that mention it',
        count: view.mentioning.length,
        more: view.next != null,
        open: open,
        onToggle: () => widget.links.mentionsOpen.value = !open,
        action: open && widget.editable
            ? LabelButton(
                'Link all',
                busy: view.busy.isNotEmpty,
                onPressed: view.busy.isEmpty ? () => widget.links.linkAll(_ask) : null,
              )
            : null,
      ),
      Reveal(
        open: open,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final page in view.mentioning)
              _MentionCard(
                key: ValueKey(page.path),
                page: page,
                busy: view.busy.contains(page.path),
                editable: widget.editable,
                onOpen: widget.onOpenPage,
                onLink: (mention) => widget.links.linkOne(page, mention),
              ),
            if (view.next != null)
              Align(
                alignment: Alignment.centerLeft,
                child: LabelButton('Show more pages', onPressed: widget.links.showMore),
              ),
          ],
        ),
      ),
    ],
  );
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

class _MentionCard extends StatelessWidget {
  const _MentionCard({
    super.key,
    required this.page,
    required this.busy,
    required this.editable,
    required this.onOpen,
    required this.onLink,
  });

  final MentioningPage page;
  final bool busy;
  final bool editable;
  final void Function(String path, String title)? onOpen;
  final void Function(Mention mention) onLink;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final more = page.more;
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.md),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          FootPageTitle(path: page.path, title: page.title, onOpen: onOpen),
          for (final mention in page.mentions)
            Padding(
              padding: const EdgeInsets.only(left: Space.xl, top: Space.xxs),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Expanded(child: _Sentence(mention: mention)),
                  if (editable) ...[
                    const SizedBox(width: Space.sm),
                    LabelButton(
                      'Link it',
                      busy: busy,
                      onPressed: busy ? null : () => onLink(mention),
                    ),
                  ],
                ],
              ),
            ),
          if (more > 0)
            Padding(
              padding: const EdgeInsets.only(left: Space.xl, top: Space.xxs),
              child: Text(
                more == 1 ? '1 more mention on this page' : '$more more mentions on this page',
                style: TextStyle(fontSize: Font.small, color: palette.faint),
              ),
            ),
        ],
      ),
    );
  }
}

// A mention's sentence, its name as written picked out.
class _Sentence extends StatelessWidget {
  const _Sentence({required this.mention});

  final Mention mention;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final style = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted);
    return Padding(
      padding: const EdgeInsets.only(top: Space.tight),
      child: Text.rich(
        TextSpan(
          style: style,
          children: [
            TextSpan(text: mention.before),
            TextSpan(
              text: mention.name,
              style: TextStyle(
                color: palette.text,
                fontWeight: FontWeight.w600,
                backgroundColor: palette.selected,
              ),
            ),
            TextSpan(text: mention.after),
          ],
        ),
      ),
    );
  }
}
