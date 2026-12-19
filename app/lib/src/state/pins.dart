// Pages pinned to the top of the sidebar (docs/03 §4), per vault and per device: a personal
// shortcut, so the notes' files never change for it. Kept as the React app keeps them
// (src/pages/pins.js): the key `pins:<vault folder>` holding the pinned paths in order.
import 'package:flutter/foundation.dart';

import '../core/device_store.dart';
import '../rust/api/app.dart';
import 'page_paths.dart';

class Pins {
  Pins(this._store);

  final DeviceStore _store;
  var _key = 'pins:';
  final _paths = ValueNotifier<List<String>>(const []);

  // The pinned paths, in the order shown.
  ValueListenable<List<String>> get paths => _paths;

  bool has(String path) => _paths.value.contains(path);

  // Reads the pins kept for the vault at `root`. A pin whose page isn't listed stays kept,
  // only unshown, as the React app has it.
  void load(String? root) {
    _key = 'pins:${root ?? ''}';
    final kept = _store.read(_key);
    _paths.value = kept is List ? kept.whereType<String>().toList() : const [];
  }

  // Pins `path` at the end, or unpins it.
  void toggle(String path) =>
      _keep(has(path) ? [..._paths.value.where((pin) => pin != path)] : [..._paths.value, path]);

  // Moves the pin `path` to position `to` (0 first).
  void move(String path, int to) {
    final list = [..._paths.value];
    final at = list.indexOf(path);
    if (at < 0) return;
    list.removeAt(at);
    final place = to.clamp(0, list.length);
    if (place == at) return;
    list.insert(place, path);
    _keep(list);
  }

  // Pins follow their pages' moves.
  void followMoves(List<MovedPage> moves) {
    final moved = [for (final pin in _paths.value) movedPath(pin, moves)];
    if (!listEquals(moved, _paths.value)) _keep(moved);
  }

  // Drops the pins of `page` and its sub-pages, as they went to the Bin; the result pins
  // them again, in their old places, if Undo puts them back.
  PutBack forget(String page) {
    final gone = [
      for (final (at, pin) in _paths.value.indexed)
        if (isWithin(pin, page)) (at, pin),
    ];
    if (gone.isNotEmpty) _keep([..._paths.value.where((pin) => !isWithin(pin, page))]);
    return (back) {
      final list = [..._paths.value];
      for (final (at, pin) in gone) {
        final path = rebased(pin, page, back);
        if (!list.contains(path)) list.insert(at.clamp(0, list.length), path);
      }
      if (gone.isNotEmpty) _keep(list);
    };
  }

  void _keep(List<String> next) {
    _paths.value = next;
    _store.write(_key, next);
  }
}
