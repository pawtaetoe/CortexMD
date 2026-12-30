// The sidebar's full-text search (React's useNoteSearch): app-core searches page text a
// moment after the last keystroke, and only the newest search's answer shows. While one
// runs, the last results stay up.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/app.dart';

// Wait after the last keystroke before searching.
const searchDelay = Duration(milliseconds: 150);

enum SearchStatus { idle, pending, ready, failed }

@immutable
class SearchResults {
  const SearchResults(this.status, this.hits, {this.query = '', this.failure = ''});

  static const idle = SearchResults(SearchStatus.idle, []);

  final SearchStatus status;
  final List<SearchHit> hits;
  // What the hits matched, which trails the box while the next search runs.
  final String query;
  final String failure;
}

class SidebarSearch {
  SidebarSearch(this._backend, this._query) {
    _query.addListener(_typed);
  }

  final Backend _backend;
  final ValueListenable<String> _query;
  final results = ValueNotifier<SearchResults>(SearchResults.idle);
  // The bench sets none, timing the search itself.
  var delay = searchDelay;
  Timer? _soon;
  var _asked = 0;

  void _typed() {
    _soon?.cancel();
    final query = _query.value.trim();
    final asked = ++_asked;
    if (query.isEmpty) {
      results.value = SearchResults.idle;
      return;
    }
    if (results.value.status != SearchStatus.pending) {
      final shown = results.value;
      results.value = SearchResults(SearchStatus.pending, shown.hits, query: shown.query);
    }
    _soon = Timer(delay, () => _search(query, asked));
  }

  Future<void> _search(String query, int asked) async {
    SearchResults found;
    try {
      final hits = await _backend.search(query);
      found = SearchResults(SearchStatus.ready, hits, query: query);
    } on Object catch (error) {
      found = SearchResults(SearchStatus.failed, const [], failure: failureWords(error));
    }
    if (asked == _asked) results.value = found;
  }

  void dispose() {
    _soon?.cancel();
    _query.removeListener(_typed);
    results.dispose();
  }
}
