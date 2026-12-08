// The pages opened last, newest first, kept per vault on the device (docs/03 §4 item 6,
// Recent). They follow moves.
import 'package:flutter/foundation.dart';

import '../core/device_store.dart';
import '../rust/api/app.dart';
import 'page_paths.dart';

@immutable
class RecentPage {
  const RecentPage(this.path, this.title);

  final String path;
  final String title;
}

// Kept, more than the palette shows, so leaving pages out still leaves five.
const _kept = 12;

class Recents {
  Recents(this._store);

  final DeviceStore _store;
  var _key = 'recents';
  var pages = <RecentPage>[];

  // Reads the list kept for the vault at `root`, leaving out pages `exists` no longer finds.
  void load(String? root, bool Function(String path) exists) {
    _key = 'recents:${root ?? ''}';
    final kept = _store.read(_key);
    pages = [
      if (kept is List)
        for (final entry in kept.whereType<Map>())
          if (entry['path'] is String && exists(entry['path'] as String))
            RecentPage(entry['path'] as String, entry['title'] as String? ?? ''),
    ];
  }

  void opened(String path, String title) {
    pages = [RecentPage(path, title), ...pages.where((page) => page.path != path)];
    if (pages.length > _kept) pages = pages.sublist(0, _kept);
    _save();
  }

  // The last `count` opened, leaving out the page open now.
  List<RecentPage> latest(String? openPath, {int count = 5}) =>
      pages.where((page) => page.path != openPath).take(count).toList();

  void followMoves(List<MovedPage> moves) {
    pages = [for (final page in pages) RecentPage(movedPath(page.path, moves), page.title)];
    _save();
  }

  // Drops `page` and its sub-pages, as they went to the Bin.
  void forget(String page) {
    pages = [
      for (final each in pages)
        if (!isWithin(each.path, page)) each,
    ];
    _save();
  }

  void _save() => _store.write(_key, [
    for (final page in pages) {'path': page.path, 'title': page.title},
  ]);
}
