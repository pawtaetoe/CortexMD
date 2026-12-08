// Which view each page shows: its document, or its sub-pages as a Table or a Kanban board
// (docs/03 §4 item 3). Kept per vault on the device, never in the file; it follows moves.
import 'package:flutter/foundation.dart';

import '../core/device_store.dart';
import '../rust/api/app.dart';
import 'page_paths.dart';

enum PageMode { document, table, kanban }

class PageViews {
  PageViews(this._store);

  final DeviceStore _store;
  final _views = <String, PageMode>{};
  final _notifiers = <String, ValueNotifier<PageMode>>{};
  String _key = 'views:';

  // Reads the views kept for the vault at `root`.
  void load(String? root) {
    _key = 'views:${root ?? ''}';
    _views.clear();
    final kept = _store.read(_key);
    if (kept is Map) {
      for (final MapEntry(:key, :value) in kept.entries) {
        final view = PageMode.values.where((view) => view.name == value).firstOrNull;
        if (key is String && view != null) _views[key] = view;
      }
    }
    for (final MapEntry(:key, value: notifier) in _notifiers.entries) {
      notifier.value = _views[key] ?? PageMode.document;
    }
  }

  ValueListenable<PageMode> of(String path) =>
      _notifiers.putIfAbsent(path, () => ValueNotifier(_views[path] ?? PageMode.document));

  void set(String path, PageMode view) {
    view == PageMode.document ? _views.remove(path) : _views[path] = view;
    (of(path) as ValueNotifier<PageMode>).value = view;
    _keep();
  }

  // Views follow their pages when they move.
  void followMoves(List<MovedPage> moves) {
    var changed = false;
    for (final path in [..._views.keys]) {
      final now = movedPath(path, moves);
      if (now == path) continue;
      final view = _views.remove(path)!;
      _views[now] = view;
      (of(path) as ValueNotifier<PageMode>).value = PageMode.document;
      (of(now) as ValueNotifier<PageMode>).value = view;
      changed = true;
    }
    if (changed) _keep();
  }

  // Drops the views of `page` and its sub-pages, as they went to the Bin.
  void forget(String page) {
    final gone = [
      for (final path in _views.keys)
        if (isWithin(path, page)) path,
    ];
    for (final path in gone) {
      set(path, PageMode.document);
    }
  }

  void _keep() =>
      _store.write(_key, {for (final MapEntry(:key, :value) in _views.entries) key: value.name});
}
