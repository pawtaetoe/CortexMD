// A choice the device keeps for each page of the open vault (its view, its font), never in
// the page's file: each page has its own listenable, the choice follows the page when it
// moves and is dropped when the page goes to the Bin.
import 'package:flutter/foundation.dart';

import '../core/device_store.dart';
import '../rust/api/app.dart';
import 'page_paths.dart';

class KeptPerPage<T> {
  KeptPerPage(
    this._store,
    this._prefix, {
    required this.none,
    required this.encode,
    required this.decode,
  }) : _key = '$_prefix:';

  final DeviceStore _store;
  final String _prefix;
  // What a page shows with no choice of its own; setting it drops the choice.
  final T none;
  final Object Function(T value) encode;
  // A kept choice, or null for one that can't be read.
  final T? Function(Object? kept) decode;
  final _kept = <String, T>{};
  final _notifiers = <String, ValueNotifier<T>>{};
  String _key;

  // Reads the choices kept for the vault at `root`.
  void load(String? root) {
    _key = '$_prefix:${root ?? ''}';
    _kept.clear();
    final kept = _store.read(_key);
    if (kept is Map) {
      for (final MapEntry(:key, :value) in kept.entries) {
        final choice = decode(value);
        if (key is String && choice != null && choice != none) _kept[key] = choice;
      }
    }
    for (final MapEntry(:key, value: notifier) in _notifiers.entries) {
      notifier.value = _kept[key] ?? none;
    }
  }

  ValueListenable<T> of(String path) => _notifier(path);

  ValueNotifier<T> _notifier(String path) =>
      _notifiers.putIfAbsent(path, () => ValueNotifier(_kept[path] ?? none));

  void set(String path, T value) {
    value == none ? _kept.remove(path) : _kept[path] = value;
    _notifier(path).value = value;
    _keep();
  }

  // Choices follow their pages when they move.
  void followMoves(List<MovedPage> moves) {
    var changed = false;
    for (final path in [..._kept.keys]) {
      final now = movedPath(path, moves);
      if (now == path) continue;
      final value = _kept.remove(path) as T;
      _kept[now] = value;
      _notifier(path).value = none;
      _notifier(now).value = value;
      changed = true;
    }
    if (changed) _keep();
  }

  // Drops the choices of `page` and its sub-pages, as they went to the Bin; the result
  // makes them again if Undo puts them back.
  PutBack forget(String page) {
    final gone = {
      for (final MapEntry(:key, :value) in _kept.entries)
        if (isWithin(key, page)) key: value,
    };
    for (final path in gone.keys) {
      set(path, none);
    }
    return (back) {
      for (final MapEntry(:key, :value) in gone.entries) {
        set(rebased(key, page, back), value);
      }
    };
  }

  void _keep() =>
      _store.write(_key, {for (final MapEntry(:key, :value) in _kept.entries) key: encode(value)});
}
