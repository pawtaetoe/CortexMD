// Which pages changed, for the views showing a page inside another (page embeds): each
// listens to its own page's count alone, so one page changing rebuilds only what shows it.
// Counted from the vault's change events (sync, agents, other apps) and the app's own saves.
import 'package:flutter/foundation.dart';

abstract final class PageChanges {
  static final _counts = <String, ValueNotifier<int>>{};

  // Bumped each time the page at `path` (as the app names it) changes.
  static ValueListenable<int> of(String path) => _counts.putIfAbsent(path, () => ValueNotifier(0));

  static void changed(Iterable<String> paths) {
    for (final path in paths) {
      final count = _counts[path];
      if (count != null) count.value++;
    }
  }
}
