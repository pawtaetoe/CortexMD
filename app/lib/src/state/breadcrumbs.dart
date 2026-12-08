// A page's trail of holding pages (docs/03 §4, Page Header; the React app's Breadcrumbs):
// its side while two or more show, then the pages holding it, outermost first, then the page
// itself. Each crumb lists the pages beside it, in the sidebar's order.
import 'package:flutter/foundation.dart';

import '../rust/api/tree.dart';

typedef CrumbPage = ({String path, String title});

@immutable
class Crumb {
  const Crumb({
    required this.title,
    required this.beside,
    this.path,
    this.checked,
    this.current = false,
  });

  final String title;
  // The page it opens; null for a side or a folder with no page of its own, which open
  // their list instead.
  final String? path;
  // The open page, last in the trail.
  final bool current;
  // The pages next to it (for a side or folder, the pages in it), and which of them is
  // marked: its own, or the next crumb's.
  final List<CrumbPage> beside;
  final String? checked;

  @override
  bool operator ==(Object other) =>
      other is Crumb &&
      other.title == title &&
      other.path == path &&
      other.current == current &&
      other.checked == checked &&
      listEquals(other.beside, beside);

  @override
  int get hashCode => Object.hash(title, path, current, checked, Object.hashAll(beside));
}

// The trail for the page at `path` in `tree`, starting with `sideName` when given; empty for
// a top-level page with no side shown, or a page the tree doesn't list.
List<Crumb> trailOf(SideTree tree, String path, {String? sideName}) {
  final rows = tree.rows;
  final own = rows.where((row) => row.path == path).firstOrNull;
  if (own == null) return const [];
  final parts = own.key.split('/');
  // The keys of the pages holding it, outermost first; a key's depth is its parts less one.
  final holders = [for (var n = 1; n < parts.length; n++) parts.take(n).join('/')];
  if (holders.isEmpty && sideName == null) return const [];
  final byKey = {for (final row in rows) row.key: row};

  // The pages directly in `holder` (the side's top level for null), skipping folders with
  // no page of their own.
  List<CrumbPage> pagesIn(String? holder) {
    final depth = holder == null ? 0 : holder.split('/').length;
    return [
      for (final row in rows)
        if (row.path case final page?
            when row.depth == depth && (holder == null || row.key.startsWith('$holder/')))
          (path: page, title: row.title),
    ];
  }

  final held = [
    for (final holder in holders)
      (
        key: holder,
        path: byKey[holder]?.path,
        title: byKey[holder]?.title ?? holder.split('/').last,
      ),
  ];
  // The path of the crumb after the one at `at` in `held` (the page itself after the last).
  String? nextPath(int at) => at + 1 < held.length ? held[at + 1].path : path;

  return [
    if (sideName != null)
      Crumb(title: sideName, beside: pagesIn(null), checked: held.firstOrNull?.path ?? path),
    for (final (at, holder) in held.indexed)
      holder.path == null
          ? Crumb(title: holder.title, beside: pagesIn(holder.key), checked: nextPath(at))
          : Crumb(
              title: holder.title,
              path: holder.path,
              beside: pagesIn(at == 0 ? null : held[at - 1].key),
              checked: holder.path,
            ),
    Crumb(
      title: own.title,
      path: path,
      current: true,
      beside: pagesIn(held.lastOrNull?.key),
      checked: path,
    ),
  ];
}
