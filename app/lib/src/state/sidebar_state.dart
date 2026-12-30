// The sidebar's sections (docs/03 §4): each side's rows as they show, given which pages are
// unfolded and which sections are folded, and what the search box holds. Each section has its
// own listenables, so a change in one rebuilds only it.
import 'package:flutter/foundation.dart';

import '../core/device_store.dart';
import '../rust/api/app.dart';
import '../rust/api/tree.dart';
import 'page_paths.dart';

// A row as it shows: unfolded or not, and after the trees changed, how far it slides from
// (in rows) or whether it fades in.
@immutable
class VisibleRow {
  const VisibleRow(
    this.row, {
    required this.expanded,
    required this.depth,
    this.slide = 0,
    this.fresh = false,
  });

  final TreeRow row;
  final bool expanded;
  final int depth;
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
const _githubFoldedKey = 'folded-github';
const _hiddenKey = 'sidebar-hidden';

class SidebarState {
  SidebarState(this._store)
    : _folded = {...?(_store.read(_foldedKey) as List?)?.whereType<String>()},
      _githubFolded = {...?(_store.read(_githubFoldedKey) as List?)?.whereType<String>()},
      shown = ValueNotifier(_store.read(_hiddenKey) != true);

  final DeviceStore _store;
  // Whether the desktop window shows the sidebar, kept on the device.
  final ValueNotifier<bool> shown;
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
  // The unfolded rows' keys, kept per vault on the device.
  final _expanded = <String>{};
  var _expandedKey = 'expanded:';
  final Set<String> _folded;
  // The sections whose GitHub group is folded; it is open by default.
  final Set<String> _githubFolded;
  final _githubFoldedOf = <String, ValueNotifier<bool>>{};
  String failure = '';

  ValueListenable<List<VisibleRow>> rowsOf(String section) => _rowsNotifier(section);

  ValueNotifier<List<VisibleRow>> _rowsNotifier(String section) =>
      _rows.putIfAbsent(section, () => ValueNotifier(const []));

  ValueListenable<bool> foldedOf(String section) =>
      _foldedOf.putIfAbsent(section, () => ValueNotifier(_folded.contains(section)));

  ValueListenable<bool> githubFoldedOf(String section) =>
      _githubFoldedOf.putIfAbsent(section, () => ValueNotifier(_githubFolded.contains(section)));

  // Folds or unfolds a section's GitHub group, kept on the device.
  void toggleGitHub(String section) {
    final folded = _githubFolded.add(section);
    if (!folded) _githubFolded.remove(section);
    _store.write(_githubFoldedKey, _githubFolded.toList());
    (githubFoldedOf(section) as ValueNotifier<bool>).value = folded;
  }

  // Hides the sidebar, or shows it again.
  void toggleShown() {
    shown.value = !shown.value;
    _store.write(_hiddenKey, shown.value ? null : true);
  }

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

  // The page's open threads an agent started.
  int agentThreadsOf(String path) => _rowOf(path)?.agentThreads ?? 0;

  // Set when the page is a conflict copy, naming the note it was kept from.
  ConflictCopy? conflictOf(String path) => _rowOf(path)?.conflict;

  // Where `path` sits, as "Local / Projects": its side while two or more show, then the
  // titles of the pages holding it, outermost first, a plain folder by its name; '' at a lone
  // side's top level.
  String placeOf(String path) {
    final holders = <String>[];
    for (var at = parentOf(path); at != null; at = parentOf(at)) {
      holders.insert(
        0,
        titleOf(at) ?? plainPath(at).split('/').last.replaceFirst(RegExp(r'\.md$'), ''),
      );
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

  // Reads the unfolded pages kept for the vault at `root`, before its trees show. A key
  // whose row isn't listed stays kept, only unshown.
  void loadExpanded(String? root) {
    _expandedKey = 'expanded:${root ?? ''}';
    final kept = _store.read(_expandedKey);
    _expanded
      ..clear()
      ..addAll(kept is List ? kept.whereType<String>() : const <String>[]);
  }

  // Unfolded pages and folders stay unfolded where `moves` took them.
  void followMoves(List<MovedPage> moves) {
    final moved = {for (final key in _expanded) movedKey(key, moves)};
    if (setEquals(moved, _expanded)) return;
    _expanded
      ..clear()
      ..addAll(moved);
    _keepExpanded();
  }

  // Drops `page` and its sub-pages from the unfolded ones, as they went to the Bin; the
  // result unfolds them again, for the next showing of the trees, if Undo puts them back.
  PutBack forget(String page) {
    final gone = [..._expanded.where((key) => isWithin(key, page))];
    _expanded.removeAll(gone);
    if (gone.isNotEmpty) _keepExpanded();
    return (back) {
      if (gone.isEmpty) return;
      _expanded.addAll([for (final key in gone) rebased(key, page, back)]);
      _keepExpanded();
    };
  }

  // Folds or unfolds the page at `key`; only its section changes. Rows below slide to their
  // new place and sub-pages shown fade in.
  void toggle(String key) {
    if (!_expanded.remove(key)) _expanded.add(key);
    _keepExpanded();
    _refreshMoving(sideOf(key));
  }

  // Folds every page of the section `id` (Collapse all), the rows left sliding up.
  void collapseAll(String id) {
    final before = _expanded.length;
    _expanded.removeWhere((key) => sideOf(key) == id);
    if (_expanded.length == before) return;
    _keepExpanded();
    _refreshMoving(id);
  }

  // Unfolds the page at `path`, so a sub-page just made shows under it; `show: false` leaves
  // it for the next showing of the trees.
  void unfold(String path, {bool show = true}) {
    if (!_expanded.add(path.replaceFirst(RegExp(r'\.md$'), ''))) return;
    _keepExpanded();
    if (show) _refresh(sideOf(path));
  }

  // Folds or unfolds a whole section, kept on the device; unfolded rows fade in.
  void toggleSection(String id) => _setFolded(id, !_folded.contains(id));

  // Unfolds the section holding `path`, as the open page's side unfolds (docs/03 §4).
  void reveal(String path) {
    final id = sideOf(path);
    if (_folded.contains(id)) _setFolded(id, false);
  }

  // Unfolds its section and the pages holding `path`, so its row shows in the tree; instant,
  // so the scroll to it lands at once.
  void revealPage(String path) {
    reveal(path);
    var changed = false;
    for (var at = parentOf(path); at != null; at = parentOf(at)) {
      changed |= _expanded.add(at.replaceFirst(RegExp(r'\.md$'), ''));
    }
    if (!changed) return;
    _keepExpanded();
    _refresh(sideOf(path));
  }

  void _keepExpanded() => _store.write(_expandedKey, _expanded.toList());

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
    _refreshMoving(id);
  }

  // What the search box holds; its results show in place of the trees.
  void search(String query) => filter.value = query;

  // A section's rows after a fold here, sliding from where they showed.
  void _refreshMoving(String id) {
    generation++;
    changedAt = DateTime.now();
    _refresh(id, moves: const []);
  }

  // A section's rows as they show now; with `moves`, with motion from how they showed.
  void _refresh(String id, {List<MovedPage>? moves}) {
    final tree = _trees[id];
    if (tree == null) return;
    final notifier = _rowsNotifier(id);
    final List<VisibleRow> next;
    if (_folded.contains(id)) {
      next = const [];
    } else {
      final unfolded = unfoldedRows(tree.rows, _expanded);
      next = moves == null ? unfolded : withMotion(notifier.value, unfolded, moves);
    }
    notifier.value = next;
  }
}
