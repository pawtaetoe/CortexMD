// The sidebar's sections (docs/03 §4): each side's rows as they show, given which pages are
// unfolded, which sections are folded and what the search box holds. Each section has its
// own listenables, so a change in one rebuilds only it.
import 'package:flutter/foundation.dart';

import '../core/device_store.dart';
import '../rust/api/app.dart';
import '../rust/api/tree.dart';
import 'page_paths.dart';

// A row as it shows: unfolded or not, in a search the title of the page holding it, and
// after the trees changed, how far it slides from (in rows) or whether it fades in.
@immutable
class VisibleRow {
  const VisibleRow(
    this.row, {
    required this.expanded,
    required this.depth,
    this.parentTitle,
    this.slide = 0,
    this.fresh = false,
  });

  final TreeRow row;
  final bool expanded;
  final int depth;
  final String? parentTitle;
  final int slide;
  final bool fresh;
}

// Rows of `rows` under unfolded pages only, in tree order.
List<VisibleRow> unfoldedRows(List<TreeRow> rows, Set<String> expanded) {
  final shown = <VisibleRow>[];
  var at = 0;
  while (at < rows.length) {
    final row = rows[at];
    final open = expanded.contains(row.key);
    shown.add(VisibleRow(row, expanded: open, depth: row.depth));
    at += open ? 1 : 1 + row.descendants;
  }
  return shown;
}

// Pages of `rows` whose title holds `query` (any case), flat, each with its parent's title.
List<VisibleRow> matchingRows(List<TreeRow> rows, String query) {
  final needle = query.toLowerCase();
  final holders = <String>[];
  final shown = <VisibleRow>[];
  for (final row in rows) {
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

// A row key after `moves`: a page's by its path, a folder with no page of its own by the
// nearest moved page holding it (docs/03 §4, FLIP Moves, Sidebar).
String movedKey(String key, List<MovedPage> moves) {
  for (final move in moves) {
    final from = move.from.replaceFirst(RegExp(r'\.md$'), '');
    final to = move.to.replaceFirst(RegExp(r'\.md$'), '');
    if (key == from) return to;
    if (key.startsWith('$from/')) return to + key.substring(from.length);
  }
  return key;
}

// `next` with each row's slide from where it showed in `before`, and rows new to the
// section marked to fade in.
List<VisibleRow> withMotion(List<VisibleRow> before, List<VisibleRow> next, List<MovedPage> moves) {
  final was = <String, int>{
    for (final (at, shown) in before.indexed) movedKey(shown.row.key, moves): at,
  };
  return [
    for (final (at, shown) in next.indexed)
      VisibleRow(
        shown.row,
        expanded: shown.expanded,
        depth: shown.depth,
        parentTitle: shown.parentTitle,
        slide: was.containsKey(shown.row.key) ? was[shown.row.key]! - at : 0,
        fresh: !was.containsKey(shown.row.key),
      ),
  ];
}

// What a section's heading shows (docs/03 §4, docs/06): the side, its name and badges.
@immutable
class Section {
  const Section({
    required this.id,
    required this.kind,
    required this.name,
    this.badge,
    this.archived = false,
    this.sharer,
    this.writable = true,
  });

  Section.of(SideTree tree)
    : this(
        id: tree.id,
        kind: tree.kind,
        name: tree.name,
        badge: tree.badge,
        archived: tree.archived,
        sharer: tree.sharer,
        writable: tree.writable,
      );

  final String id;
  final SideKind kind;
  final String name;
  final String? badge;
  final bool archived;
  final String? sharer;
  final bool writable;

  @override
  bool operator ==(Object other) =>
      other is Section &&
      other.id == id &&
      other.kind == kind &&
      other.name == name &&
      other.badge == badge &&
      other.archived == archived &&
      other.sharer == sharer &&
      other.writable == writable;

  @override
  int get hashCode => Object.hash(id, kind, name, badge, archived, sharer, writable);
}

enum TreesStatus { loading, ready, failed }

const _foldedKey = 'folded-sections';

class SidebarState {
  SidebarState(this._store)
    : _folded = {...?(_store.read(_foldedKey) as List?)?.whereType<String>()};

  final DeviceStore _store;
  // The sections shown, in order: Server, Shared with me, Spaces, then Local.
  final sections = ValueNotifier<List<Section>>(const []);
  final status = ValueNotifier<TreesStatus>(TreesStatus.loading);
  final filter = ValueNotifier<String>('');
  // Counts the trees shown, for what reads them (the breadcrumbs).
  final treesShown = ValueNotifier<int>(0);
  // Bumped each time the trees change, so rows slide once per change; rows first built a
  // while after it (scrolled to) just show.
  var generation = 0;
  var changedAt = DateTime.fromMillisecondsSinceEpoch(0);
  final _rows = <String, ValueNotifier<List<VisibleRow>>>{};
  final _foldedOf = <String, ValueNotifier<bool>>{};
  final _trees = <String, SideTree>{};
  final _expanded = <String>{};
  final Set<String> _folded;
  String failure = '';

  ValueListenable<List<VisibleRow>> rowsOf(String section) => _rowsNotifier(section);

  ValueNotifier<List<VisibleRow>> _rowsNotifier(String section) =>
      _rows.putIfAbsent(section, () => ValueNotifier(const []));

  ValueListenable<bool> foldedOf(String section) =>
      _foldedOf.putIfAbsent(section, () => ValueNotifier(_folded.contains(section)));

  // Every page's path and title, for keeping only pages still there.
  Map<String, String> get pageTitles => {
    for (final tree in _trees.values)
      for (final row in tree.rows)
        if (row.path != null) row.path!: row.title,
  };

  TreeRow? _rowOf(String path) =>
      _trees[sideOf(path)]?.rows.where((row) => row.path == path).firstOrNull;

  String? titleOf(String path) => _rowOf(path)?.title;

  // The page's emoji, if it has one.
  String? iconOf(String path) => _rowOf(path)?.icon;

  // Where `path` sits, as "Local / Projects": its side while two or more show, then the
  // titles of the pages holding it, outermost first; '' at a lone side's top level.
  String placeOf(String path) {
    final holders = <String>[];
    for (var at = parentOf(path); at != null; at = parentOf(at)) {
      holders.insert(0, titleOf(at) ?? plainPath(at).split('/').last);
    }
    final side = sections.value.length > 1 ? section(sideOf(path))?.name : null;
    return [?side, ...holders].join(' / ');
  }

  Section? section(String id) => sections.value.where((section) => section.id == id).firstOrNull;

  // Shows `trees`; rows that `moves` or a re-sort shifted slide, and rows new to a section
  // fade in, except on the first showing.
  void showTrees(List<SideTree> trees, {List<MovedPage> moves = const []}) {
    final first = status.value != TreesStatus.ready;
    _trees
      ..clear()
      ..addEntries(trees.map((tree) => MapEntry(tree.id, tree)));
    final shown = [for (final tree in trees) Section.of(tree)];
    if (!listEquals(shown, sections.value)) sections.value = shown;
    generation++;
    changedAt = DateTime.now();
    for (final tree in trees) {
      _refresh(tree.id, moves: first ? null : moves);
    }
    status.value = TreesStatus.ready;
    treesShown.value++;
  }

  // The side `id`'s pages as app-core listed them, in the sidebar's order.
  SideTree? treeOf(String id) => _trees[id];

  void showFailure(String words) {
    failure = words;
    status.value = TreesStatus.failed;
  }

  bool isExpanded(String key) => _expanded.contains(key);

  // Folds or unfolds the page at `key`; only its section changes, and nothing slides.
  void toggle(String key) {
    if (!_expanded.remove(key)) _expanded.add(key);
    _refresh(sideOf(key));
  }

  // Folds every page of the section `id` (Collapse all); nothing slides.
  void collapseAll(String id) {
    final before = _expanded.length;
    _expanded.removeWhere((key) => sideOf(key) == id);
    if (_expanded.length != before) _refresh(id);
  }

  // Unfolds the page at `path`, so a sub-page just made shows under it; `show: false` leaves
  // it for the next showing of the trees.
  void unfold(String path, {bool show = true}) {
    if (_expanded.add(path.replaceFirst(RegExp(r'\.md$'), '')) && show) _refresh(sideOf(path));
  }

  // Folds or unfolds a whole section, kept on the device; folding is instant.
  void toggleSection(String id) => _setFolded(id, !_folded.contains(id));

  // Unfolds the section holding `path`, as the open page's side unfolds (docs/03 §4).
  void reveal(String path) {
    final id = sideOf(path);
    if (_folded.contains(id)) _setFolded(id, false);
  }

  // Shows only the section `id`, folding the other sides' (the palette's switch side).
  void showOnly(String id) {
    for (final section in sections.value) {
      _setFolded(section.id, section.id != id);
    }
  }

  void _setFolded(String id, bool folded) {
    if (_folded.contains(id) == folded) return;
    folded ? _folded.add(id) : _folded.remove(id);
    _store.write(_foldedKey, _folded.toList());
    (foldedOf(id) as ValueNotifier<bool>).value = folded;
    _refresh(id);
  }

  void search(String query) {
    if (filter.value == query) return;
    filter.value = query;
    for (final section in sections.value) {
      _refresh(section.id);
    }
  }

  // A section's rows as they show now; with `moves`, with motion from how they showed.
  void _refresh(String id, {List<MovedPage>? moves}) {
    final tree = _trees[id];
    if (tree == null) return;
    final query = filter.value.trim();
    final notifier = _rowsNotifier(id);
    final List<VisibleRow> next;
    if (query.isNotEmpty) {
      next = matchingRows(tree.rows, query);
    } else if (_folded.contains(id)) {
      next = const [];
    } else {
      final unfolded = unfoldedRows(tree.rows, _expanded);
      next = moves == null ? unfolded : withMotion(notifier.value, unfolded, moves);
    }
    notifier.value = next;
  }
}
