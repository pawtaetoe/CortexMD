// The sidebar's sections: each side's rows as they show, given which pages are unfolded
// and what the search box holds. Each side has its own listenable, so a change on one
// side rebuilds only its section.
import 'package:flutter/foundation.dart';

import '../rust/api/tree.dart';

const serverPrefix = 'server:';

// A row as it shows: unfolded or not, and in a search, the title of the page holding it.
@immutable
class VisibleRow {
  const VisibleRow(this.row, {required this.expanded, required this.depth, this.parentTitle});

  final TreeRow row;
  final bool expanded;
  final int depth;
  final String? parentTitle;
}

// Rows of `tree` under unfolded pages only, in tree order.
List<VisibleRow> unfoldedRows(SideTree tree, Set<String> expanded) {
  final shown = <VisibleRow>[];
  final rows = tree.rows;
  var at = 0;
  while (at < rows.length) {
    final row = rows[at];
    final open = expanded.contains(row.key);
    shown.add(VisibleRow(row, expanded: open, depth: row.depth));
    at += open ? 1 : 1 + row.descendants;
  }
  return shown;
}

// Pages of `tree` whose title holds `query` (any case), flat, each with its parent's title.
List<VisibleRow> matchingRows(SideTree tree, String query) {
  final needle = query.toLowerCase();
  final holders = <String>[];
  final shown = <VisibleRow>[];
  for (final row in tree.rows) {
    holders
      ..length = row.depth
      ..add(row.title);
    if (row.path != null && row.title.toLowerCase().contains(needle)) {
      final parent = row.depth == 0 ? null : holders[row.depth - 1];
      shown.add(VisibleRow(row, expanded: false, depth: 0, parentTitle: parent));
    }
  }
  return shown;
}

enum TreesStatus { loading, ready, failed }

class SidebarState {
  // The sides shown, Server first while a server is open.
  final sides = ValueNotifier<List<SideKind>>(const []);
  final status = ValueNotifier<TreesStatus>(TreesStatus.loading);
  final filter = ValueNotifier<String>('');
  final _rows = <SideKind, ValueNotifier<List<VisibleRow>>>{};
  final _trees = <SideKind, SideTree>{};
  final _expanded = <String>{};
  String failure = '';

  ValueListenable<List<VisibleRow>> rowsOf(SideKind side) => _rowsNotifier(side);

  ValueNotifier<List<VisibleRow>> _rowsNotifier(SideKind side) =>
      _rows.putIfAbsent(side, () => ValueNotifier(const []));

  void showTrees(List<SideTree> trees) {
    _trees
      ..clear()
      ..addEntries(trees.map((tree) => MapEntry(tree.side, tree)));
    final shown = trees.map((tree) => tree.side).toList();
    if (!listEquals(shown, sides.value)) sides.value = shown;
    for (final side in shown) {
      _refresh(side);
    }
    status.value = TreesStatus.ready;
  }

  void showFailure(String words) {
    failure = words;
    status.value = TreesStatus.failed;
  }

  bool isExpanded(String key) => _expanded.contains(key);

  // Folds or unfolds the page at `key`; only its side's section changes.
  void toggle(String key) {
    if (!_expanded.remove(key)) _expanded.add(key);
    _refresh(key.startsWith(serverPrefix) ? SideKind.server : SideKind.local);
  }

  void search(String query) {
    if (filter.value == query) return;
    filter.value = query;
    for (final side in sides.value) {
      _refresh(side);
    }
  }

  void _refresh(SideKind side) {
    final tree = _trees[side];
    if (tree == null) return;
    final query = filter.value.trim();
    _rowsNotifier(side).value = query.isEmpty
        ? unfoldedRows(tree, _expanded)
        : matchingRows(tree, query);
  }
}
