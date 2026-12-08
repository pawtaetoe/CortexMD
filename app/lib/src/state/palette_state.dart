// The command palette (docs/03 §4 item 6): open or shut, its query, the pages app-core's
// search found, and which is selected. A pending search keeps the last results showing.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/app.dart';

@immutable
class PaletteResults {
  const PaletteResults(this.query, this.hits, {this.failure});

  final String query;
  final List<SearchHit> hits;
  // Why the search failed, in words for the user.
  final String? failure;

  static const empty = PaletteResults('', []);
}

class PaletteState {
  PaletteState(this._backend);

  final Backend _backend;
  final open = ValueNotifier<bool>(false);
  final results = ValueNotifier<PaletteResults>(PaletteResults.empty);
  final selected = ValueNotifier<int>(0);
  var _asked = 0;

  void show() {
    if (open.value) return;
    results.value = PaletteResults.empty;
    selected.value = 0;
    open.value = true;
  }

  void hide() => open.value = false;

  // Searches for `query`; only the newest search's answer shows.
  Future<void> search(String query) async {
    final asked = ++_asked;
    final trimmed = query.trim();
    if (trimmed.isEmpty) {
      results.value = PaletteResults.empty;
      selected.value = 0;
      return;
    }
    PaletteResults found;
    try {
      found = PaletteResults(trimmed, await _backend.search(trimmed));
    } on Object catch (error) {
      found = PaletteResults(trimmed, const [], failure: failureWords(error));
    }
    if (asked != _asked) return;
    results.value = found;
    selected.value = 0;
  }

  // Moves the selection by `by`, round from the ends.
  void move(int by) {
    final count = results.value.hits.length;
    if (count == 0) return;
    selected.value = (selected.value + by) % count;
  }

  SearchHit? get chosen {
    final hits = results.value.hits;
    return selected.value < hits.length ? hits[selected.value] : null;
  }
}
