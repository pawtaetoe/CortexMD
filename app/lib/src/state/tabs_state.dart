// Browser-style tabs (docs/03 §4 item 10). The list changes only when tabs open, close or
// move; what a tab shows is its own listenable, so opening a page in a tab rebuilds that
// tab alone.
import 'package:flutter/foundation.dart';

// What a tab shows.
@immutable
sealed class TabTarget {
  const TabTarget();
}

class PageTarget extends TabTarget {
  const PageTarget(this.path, this.title);

  final String path;
  final String title;

  @override
  bool operator ==(Object other) =>
      other is PageTarget && other.path == path && other.title == title;

  @override
  int get hashCode => Object.hash(path, title);
}

class NewTabTarget extends TabTarget {
  const NewTabTarget();
}

class SettingsTarget extends TabTarget {
  const SettingsTarget();
}

class BinTarget extends TabTarget {
  const BinTarget();
}

class TabEntry {
  TabEntry(this.id, TabTarget target) : target = ValueNotifier(target);

  final int id;
  final ValueNotifier<TabTarget> target;
}

class TabsState {
  TabsState() {
    final first = _make(const NewTabTarget());
    tabs.value = [first];
    _activate(first);
  }

  final tabs = ValueNotifier<List<TabEntry>>(const []);
  final activeId = ValueNotifier<int>(0);
  // What the active tab shows.
  final current = ValueNotifier<TabTarget>(const NewTabTarget());
  // The page the active tab shows, for the sidebar's mark; null for other views.
  final currentPath = ValueNotifier<String?>(null);
  var _nextId = 0;
  TabEntry? _active;

  TabEntry _make(TabTarget target) => TabEntry(_nextId++, target);

  TabEntry get active => _active!;

  void _activate(TabEntry entry) {
    _active?.target.removeListener(_followActive);
    _active = entry;
    entry.target.addListener(_followActive);
    activeId.value = entry.id;
    _followActive();
  }

  void _followActive() {
    final target = active.target.value;
    current.value = target;
    currentPath.value = target is PageTarget ? target.path : null;
  }

  // Shows `target` in the active tab.
  void show(TabTarget target) => active.target.value = target;

  void select(int id) {
    final entry = tabs.value.where((tab) => tab.id == id).firstOrNull;
    if (entry != null && entry != _active) _activate(entry);
  }

  // A new tab after the active one, showing `target`, made active.
  void open(TabTarget target) {
    final entry = _make(target);
    final list = [...tabs.value];
    list.insert(list.indexOf(active) + 1, entry);
    tabs.value = list;
    _activate(entry);
  }

  // Switches to the tab showing a view like `target`, else opens one beside the current.
  void openView(TabTarget target) {
    final open = tabs.value.where((tab) => tab.target.value.runtimeType == target.runtimeType);
    if (open.isNotEmpty) {
      select(open.first.id);
    } else {
      this.open(target);
    }
  }

  // Closes the tab `id`; the one to its right shows, else the one to its left, and the
  // last tab leaves one New tab.
  void close(int id) {
    final list = [...tabs.value];
    final at = list.indexWhere((tab) => tab.id == id);
    if (at < 0) return;
    final closing = list.removeAt(at);
    if (list.isEmpty) list.add(_make(const NewTabTarget()));
    tabs.value = list;
    if (closing == _active) _activate(list[at < list.length ? at : list.length - 1]);
  }

  // The next or previous tab, round from the ends.
  void step(int by) {
    final list = tabs.value;
    final at = list.indexOf(active);
    _activate(list[(at + by) % list.length]);
  }
}
