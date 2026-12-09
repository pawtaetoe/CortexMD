// The foot of a page (docs/03 §4): Linked from, the pages linking here with the line that
// links, then Mentioned in, the pages naming this one without a link, each sentence with
// the name picked out, Link it on each and Link all over them. Read when it first shows.
import 'package:flutter/material.dart';

import '../../rust/api/page_links.dart';
import '../../state/page_links.dart';
import '../buttons.dart';
import '../confirm.dart';
import '../pressable.dart';
import '../tokens.dart';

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
    return Padding(
      padding: const EdgeInsets.only(top: Space.xl, bottom: Space.xxl),
      child: ValueListenableBuilder<PageLinksView>(
        valueListenable: widget.links.view,
        builder: (context, view, _) {
          final failure = view.failure;
          if (failure != null && view.linking.isEmpty && view.mentioning.isEmpty) {
            return _Failed(words: failure, onRetry: widget.links.load);
          }
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Divider(height: 1, thickness: 1, color: palette.border),
              const SizedBox(height: Space.lg),
              _Heading(title: 'Linked from', count: view.loading ? null : view.linking.length),
              if (view.loading)
                const _Quiet('Looking for links…')
              else if (view.linking.isEmpty)
                const _Quiet('No pages link here yet.')
              else
                for (final page in view.linking) _LinkingRow(page: page, onOpen: widget.onOpenPage),
              const SizedBox(height: Space.xl),
              _Heading(
                title: 'Mentioned in',
                count: view.loading ? null : view.mentioning.length,
                more: view.next != null,
                action: widget.editable && view.mentioning.isNotEmpty
                    ? LabelButton(
                        'Link all',
                        busy: view.busy.isNotEmpty,
                        onPressed: view.busy.isEmpty ? () => widget.links.linkAll(_ask) : null,
                      )
                    : null,
              ),
              if (view.loading)
                const _Quiet('Looking for mentions…')
              else if (view.mentioning.isEmpty)
                const _Quiet('No other page names this one without a link.')
              else ...[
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
            ],
          );
        },
      ),
    );
  }
}

class _Heading extends StatelessWidget {
  const _Heading({required this.title, required this.count, this.more = false, this.action});

  final String title;
  // Null while reading.
  final int? count;
  // More than `count` match.
  final bool more;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final count = this.count;
    final action = this.action;
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: Row(
        children: [
          Semantics(
            header: true,
            child: Text(
              title,
              style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text),
            ),
          ),
          if (count != null && count > 0) ...[
            const SizedBox(width: Space.sm),
            Text(
              more ? '$count+' : '$count',
              style: TextStyle(fontSize: Font.small, color: palette.faint),
            ),
          ],
          const Spacer(),
          ?action,
        ],
      ),
    );
  }
}

class _Quiet extends StatelessWidget {
  const _Quiet(this.words);

  final String words;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: Space.xs),
    child: Text(
      words,
      style: TextStyle(fontSize: Font.ui, color: Palette.of(context).faint),
    ),
  );
}

// A page's title that opens it.
class _PageTitle extends StatelessWidget {
  const _PageTitle({required this.path, required this.title, required this.onOpen});

  final String path;
  final String title;
  final void Function(String path, String title)? onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = title.isEmpty ? 'Untitled' : title;
    final onOpen = this.onOpen;
    return Pressable(
      label: 'Open $shown',
      onPressed: onOpen == null ? null : () => onOpen(path, shown),
      padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: 2),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(Icons.description_outlined, size: 15, color: palette.muted),
          const SizedBox(width: Space.xs),
          Flexible(
            child: Text(
              shown,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w500, color: palette.text),
            ),
          ),
        ],
      ),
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
          _PageTitle(path: page.path, title: page.title, onOpen: onOpen),
          if (page.snippet.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(left: Space.xl, top: 2),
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
          _PageTitle(path: page.path, title: page.title, onOpen: onOpen),
          for (final mention in page.mentions)
            Padding(
              padding: const EdgeInsets.only(left: Space.xl, top: 2),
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
              padding: const EdgeInsets.only(left: Space.xl, top: 2),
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
      padding: const EdgeInsets.only(top: 6),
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
                backgroundColor: palette.accent.withAlpha(0x26),
              ),
            ),
            TextSpan(text: mention.after),
          ],
        ),
      ),
    );
  }
}

class _Failed extends StatelessWidget {
  const _Failed({required this.words, required this.onRetry});

  final String words;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Row(
      children: [
        Expanded(
          child: Text(
            'Couldn’t find the pages linking here. $words',
            style: TextStyle(fontSize: Font.ui, color: palette.error),
          ),
        ),
        LabelButton('Try again', onPressed: onRetry),
      ],
    );
  }
}
