// The sidebar's search results in place of the trees (React's SearchResults): each page whose
// text holds the words, its title over where it sits and the words around the match. Older
// results stay up while a new search runs.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';

import '../../rust/api/app.dart';
import '../../state/sidebar_search.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../keys.dart';
import '../kit/match_text.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../title_morph.dart';
import '../kit/tokens.dart';

class SearchResultsList extends StatefulWidget {
  const SearchResultsList({
    super.key,
    required this.workspace,
    required this.onOpen,
    required this.skeleton,
    this.touch = false,
  });

  final Workspace workspace;
  final PageOpener onOpen;
  // Shown before the first results come.
  final Widget skeleton;
  final bool touch;

  @override
  State<SearchResultsList> createState() => _SearchResultsListState();
}

class _SearchResultsListState extends State<SearchResultsList> {
  ValueNotifier<SearchResults> get _results => widget.workspace.pageSearch.results;

  @override
  void initState() {
    super.initState();
    _results.addListener(_announceCount);
  }

  @override
  void didUpdateWidget(SearchResultsList old) {
    super.didUpdateWidget(old);
    old.workspace.pageSearch.results.removeListener(_announceCount);
    _results.addListener(_announceCount);
  }

  @override
  void dispose() {
    _results.removeListener(_announceCount);
    super.dispose();
  }

  // Each finished search with hits sets the results once; no hits reads out below.
  void _announceCount() {
    final results = _results.value;
    if (results.status != SearchStatus.ready || results.hits.isEmpty) return;
    final pages = results.hits.map((hit) => hit.path).toSet().length;
    final said = pages == 1 ? '1 page matches' : '$pages pages match';
    SemanticsService.sendAnnouncement(View.of(context), said, Directionality.of(context));
  }

  @override
  Widget build(BuildContext context) {
    final workspace = widget.workspace;
    final palette = Palette.of(context);
    final words = TextStyle(fontSize: Font.ui, color: palette.muted);
    return ValueListenableBuilder<SearchResults>(
      valueListenable: _results,
      builder: (context, results, _) {
        final waiting = results.status == SearchStatus.pending && results.hits.isEmpty;
        if (results.status == SearchStatus.idle || waiting) return widget.skeleton;
        if (results.status == SearchStatus.failed) {
          return Semantics(
            liveRegion: true,
            child: Padding(
              padding: const EdgeInsets.all(Space.sm),
              child: Text(
                'Search failed. ${results.failure}',
                style: TextStyle(fontSize: Font.ui, color: palette.error),
              ),
            ),
          );
        }
        if (results.hits.isEmpty) {
          return Semantics(
            liveRegion: true,
            child: Padding(
              padding: const EdgeInsets.all(Space.sm),
              child: Text('No pages match.', style: words),
            ),
          );
        }
        return Semantics(
          label: 'Search results',
          container: true,
          explicitChildNodes: true,
          child: ListView.builder(
            itemCount: results.hits.length,
            // A page can match twice: in its own text and in an attachment it embeds.
            itemBuilder: (context, at) => SearchResultRow(
              key: ValueKey('$at:${results.hits[at].path}'),
              hit: results.hits[at],
              query: results.query,
              place: workspace.sidebar.placeOf(results.hits[at].path),
              current: workspace.tabs.currentPath,
              onOpen: widget.onOpen,
              touch: widget.touch,
            ),
          ),
        );
      },
    );
  }
}

// One result; public so render-scope tests can count its rebuilds.
class SearchResultRow extends StatelessWidget {
  const SearchResultRow({
    super.key,
    required this.hit,
    required this.query,
    required this.place,
    required this.current,
    required this.onOpen,
    required this.touch,
  });

  final SearchHit hit;
  final String query;
  // Where the page sits, as "Local / Projects"; '' at a lone side's top level.
  final String place;
  final ValueListenable<String?> current;
  final PageOpener onOpen;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final detail = [
      if (place.isNotEmpty) place,
      if (hit.snippet.isNotEmpty) hit.snippet,
    ].join(' · ');
    return ValueSelector<String?, bool>(
      listenable: current,
      select: (path) => path == hit.path,
      builder: (context, open, _) => Pressable(
        onPressed: () => onOpen(hit.path, hit.title, clickIntent()),
        onMiddleClick: () => onOpen(hit.path, hit.title, clickIntent(middle: true)),
        selected: open,
        padding: EdgeInsets.symmetric(
          horizontal: Space.tight,
          vertical: touch ? Space.snug : Space.xs,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            MorphSource(
              path: hit.path,
              fontSize: Font.ui,
              child: MatchText(
                hit.title,
                query: query,
                style: TextStyle(
                  fontSize: Font.ui,
                  color: palette.text,
                  fontWeight: open ? FontWeight.w600 : FontWeight.w400,
                ),
              ),
            ),
            if (detail.isNotEmpty)
              MatchText(
                detail,
                query: query,
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
          ],
        ),
      ),
    );
  }
}
