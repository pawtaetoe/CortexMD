// The command palette (docs/03 §4 item 6): open or shut, its query, and what it lists. An
// empty query lists the recent pages, then the commands; a query lists the pages app-core's
// search found, then the commands whose names match. A pending search keeps the last
// results showing.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import 'recents.dart';

// Something the palette runs, named as the user knows it.
@immutable
class PaletteCommand {
  const PaletteCommand(this.id, this.label, this.run, {this.keywords = const [], this.hint = ''});

  final String id;
  final String label;
  final List<String> keywords;
  // What it does, under its name; none says "Command".
  final String hint;
  final Future<void> Function() run;

  bool matches(String needle) =>
      label.toLowerCase().contains(needle) || keywords.any((word) => word.startsWith(needle));
}

@immutable
sealed class PaletteItem {
  const PaletteItem();
}

class PageItem extends PaletteItem {
  const PageItem(this.path, this.title, {this.place = '', this.snippet = '', this.recent = false});

  final String path;
  final String title;
  // Where it sits ("Projects / Native app"), so same-named pages tell apart.
  final String place;
  final String snippet;
  final bool recent;
}

class CommandItem extends PaletteItem {
  const CommandItem(this.command);

  final PaletteCommand command;
}

@immutable
class PaletteResults {
  const PaletteResults(this.query, this.items, {this.failure});

  final String query;
  final List<PaletteItem> items;
  // Why the search failed, in words for the user.
  final String? failure;

  static const empty = PaletteResults('', []);

  bool get foundPages => items.any((item) => item is PageItem);
}

class PaletteState {
  PaletteState(
    this._backend, {
    required this.commands,
    required this.recents,
    required this.placeOf,
  });

  final Backend _backend;
  // The commands that apply now (a side switch only while two sides show).
  final List<PaletteCommand> Function() commands;
  // The recent pages to list, the open one left out.
  final List<RecentPage> Function() recents;
  final String Function(String path) placeOf;
  final open = ValueNotifier<bool>(false);
  final results = ValueNotifier<PaletteResults>(PaletteResults.empty);
  final selected = ValueNotifier<int>(0);
  var _asked = 0;

  void show() {
    if (open.value) return;
    _asked++;
    results.value = _idle();
    selected.value = 0;
    open.value = true;
  }

  void hide() => open.value = false;

  PaletteResults _idle() => PaletteResults('', [
    for (final page in recents())
      PageItem(page.path, page.title, place: placeOf(page.path), recent: true),
    for (final command in commands()) CommandItem(command),
  ]);

  // Searches for `query`; only the newest search's answer shows.
  Future<void> search(String query) async {
    final asked = ++_asked;
    final trimmed = query.trim();
    if (trimmed.isEmpty) {
      results.value = _idle();
      selected.value = 0;
      return;
    }
    final needle = trimmed.toLowerCase();
    final matching = [
      for (final command in commands())
        if (command.matches(needle)) CommandItem(command),
    ];
    PaletteResults found;
    try {
      final hits = await _backend.search(trimmed);
      found = PaletteResults(trimmed, [
        for (final hit in hits)
          PageItem(hit.path, hit.title, place: placeOf(hit.path), snippet: hit.snippet),
        ...matching,
      ]);
    } on Object catch (error) {
      found = PaletteResults(trimmed, matching, failure: failureWords(error));
    }
    if (asked != _asked) return;
    results.value = found;
    selected.value = 0;
  }

  // Moves the selection by `by`, round from the ends.
  void move(int by) {
    final count = results.value.items.length;
    if (count == 0) return;
    selected.value = (selected.value + by) % count;
  }

  PaletteItem? get chosen {
    final items = results.value.items;
    return selected.value < items.length ? items[selected.value] : null;
  }
}
