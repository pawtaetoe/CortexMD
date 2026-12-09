// Browser-style tabs (docs/03 §4 item 10). The list changes only when tabs open, close or
// move; what a tab shows is its own listenable, so opening a page in a tab rebuilds that
// tab alone.
import 'package:flutter/foundation.dart';

import '../rust/api/app.dart';
import 'page_paths.dart';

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

// A side's Bin, each side having its own.
class BinTarget extends TabTarget {
  const BinTarget([this.side = 'local']);

  final String side;

  @override
  bool operator ==(Object other) => other is BinTarget && other.side == side;

  @override
  int get hashCode => side.hashCode;
}

class CalendarTarget extends TabTarget {
  const CalendarTarget();
}

class TasksTarget extends TabTarget {
  const TasksTarget();
}

// A space's Recent changes ("Changes in Team").
class ChangesTarget extends TabTarget {
  const ChangesTarget(this.slug, this.name);

  final String slug;
  final String name;

  @override
  bool operator ==(Object other) => other is ChangesTarget && other.slug == slug;

  @override
  int get hashCode => slug.hashCode;
}

class IssuesTarget extends TabTarget {
  const IssuesTarget();
}

// A repository's admin screens (docs/04 §5).
class AdminTarget extends TabTarget {
  const AdminTarget(this.repo);

  final String repo;

  @override
  bool operator ==(Object other) => other is AdminTarget && other.repo == repo;

  @override
  int get hashCode => repo.hashCode;
}

// Where a page opens: in the active tab, or in a new tab behind or in front of it.
enum OpenIn { here, behind, front }

// Opens a page as a click asked; a plain open is `here`.
typedef PageOpener = void Function(String path, String title, [OpenIn where]);

class TabEntry {
  TabEntry(this.id, TabTarget target) : target = ValueNotifier(target);

  final int id;
  final ValueNotifier<TabTarget> target;
}

// Closed tabs kept for reopening, in memory only.
const _reopenable = 10;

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
  // Fires on any change worth keeping: tabs opened, closed, moved, switched or retargeted.
  final changes = ValueNotifier<int>(0);
  final _closed = <(int, TabTarget)>[];
  var _nextId = 0;
  TabEntry? _active;
  // The tab opened behind last since the active one changed, which the next goes after.
  TabEntry? _lastBehind;

  void _changed() => changes.value++;

  TabEntry _make(TabTarget target) {
    final entry = TabEntry(_nextId++, target);
    entry.target.addListener(_changed);
    return entry;
  }

  TabEntry get active => _active!;

  void _setTabs(List<TabEntry> list) {
    tabs.value = list;
    _changed();
  }

  void _activate(TabEntry entry) {
    _active?.target.removeListener(_followActive);
    _active = entry;
    _lastBehind = null;
    entry.target.addListener(_followActive);
    activeId.value = entry.id;
    _followActive();
    _changed();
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

  // A new tab showing `target`, after the active one or at `at`, made active unless
  // `behind`. Tabs opened behind in a row keep their order, each after the last.
  void open(TabTarget target, {int? at, bool behind = false}) {
    final entry = _make(target);
    final list = [...tabs.value];
    final last = _lastBehind;
    final after = list.indexOf(last != null && list.contains(last) ? last : active) + 1;
    list.insert((at ?? after).clamp(0, list.length), entry);
    _setTabs(list);
    if (behind) {
      _lastBehind = entry;
    } else {
      _activate(entry);
    }
  }

  // Switches to the tab showing a view like `target`, showing `target` there, else opens one
  // beside the current.
  void openView(TabTarget target) {
    final open = tabs.value.where((tab) => tab.target.value.runtimeType == target.runtimeType);
    if (open.isEmpty) return this.open(target);
    open.first.target.value = target;
    select(open.first.id);
  }

  // Closes the tab `id`; the one to its right shows, else the one to its left, and the
  // last tab leaves one New tab. The closed tab can be reopened, unless it was a New tab.
  void close(int id) {
    final list = [...tabs.value];
    final at = list.indexWhere((tab) => tab.id == id);
    if (at < 0) return;
    final closing = list.removeAt(at);
    final target = closing.target.value;
    if (target is! NewTabTarget) {
      _closed.add((at, target));
      if (_closed.length > _reopenable) _closed.removeAt(0);
    }
    if (list.isEmpty) list.add(_make(const NewTabTarget()));
    _setTabs(list);
    if (closing == _active) _activate(list[at < list.length ? at : list.length - 1]);
  }

  // Closes the tabs of `page` and its sub-pages, as they went to the Bin, and drops them
  // from the reopen list; the active one gives way as `close` says.
  void closeWithin(String page) {
    bool gone(TabTarget target) => target is PageTarget && isWithin(target.path, page);
    for (final tab in [...tabs.value]) {
      if (gone(tab.target.value)) close(tab.id);
    }
    _closed.removeWhere((closed) => gone(closed.$2));
  }

  // Reopens the last closed tab where it was; false when none is left.
  bool reopen() {
    if (_closed.isEmpty) return false;
    final (at, target) = _closed.removeLast();
    open(target, at: at);
    return true;
  }

  // The next or previous tab, round from the ends.
  void step(int by) {
    final list = tabs.value;
    final at = list.indexOf(active);
    _activate(list[(at + by) % list.length]);
  }

  // Shows the `number`th tab (1 first), or the last for 9, as Ctrl+1 to 9 do.
  void showNumbered(int number) {
    final list = tabs.value;
    if (number == 9) {
      _activate(list.last);
    } else if (number <= list.length) {
      _activate(list[number - 1]);
    }
  }

  // Moves the tab `id` to position `to` among the tabs (0 first).
  void move(int id, int to) {
    final list = [...tabs.value];
    final at = list.indexWhere((tab) => tab.id == id);
    if (at < 0) return;
    final entry = list.removeAt(at);
    final place = to.clamp(0, list.length);
    if (place == at) return;
    list.insert(place, entry);
    _setTabs(list);
  }

  // Page tabs follow `moves`, across sides too (docs/03 §4, Following Pages).
  void followMoves(List<MovedPage> moves) {
    for (final tab in tabs.value) {
      final target = tab.target.value;
      if (target is! PageTarget) continue;
      final now = movedPath(target.path, moves);
      if (now != target.path) tab.target.value = PageTarget(now, target.title);
    }
    for (final (at, (where, target)) in _closed.indexed) {
      if (target is PageTarget) {
        _closed[at] = (where, PageTarget(movedPath(target.path, moves), target.title));
      }
    }
  }

  // The tabs as kept on the device: their pages and views and which is active.
  Map<String, Object?> snapshot() => {
    'active': tabs.value.indexOf(active),
    'tabs': [for (final tab in tabs.value) _saved(tab.target.value)],
  };

  // Restores kept tabs, leaving out pages `exists` no longer finds; one New tab with none.
  void restore(Object? kept, bool Function(String path) exists) {
    if (kept is! Map) return;
    final saved = kept['tabs'];
    if (saved is! List) return;
    final targets = <TabTarget>[];
    var active = 0;
    for (final (at, entry) in saved.indexed) {
      final target = _target(entry);
      if (target == null || (target is PageTarget && !exists(target.path))) continue;
      if (at == kept['active']) active = targets.length;
      targets.add(target);
    }
    if (targets.isEmpty) return;
    final list = [for (final target in targets) _make(target)];
    _setTabs(list);
    _activate(list[active.clamp(0, list.length - 1)]);
  }

  static Map<String, Object?> _saved(TabTarget target) => switch (target) {
    PageTarget(:final path, :final title) => {'page': path, 'title': title},
    NewTabTarget() => {'view': 'new'},
    SettingsTarget() => {'view': 'settings'},
    BinTarget(:final side) => {'view': 'bin', 'side': side},
    CalendarTarget() => {'view': 'calendar'},
    TasksTarget() => {'view': 'tasks'},
    ChangesTarget(:final slug, :final name) => {'view': 'changes', 'slug': slug, 'name': name},
    IssuesTarget() => {'view': 'issues'},
    AdminTarget(:final repo) => {'view': 'admin', 'repo': repo},
  };

  static TabTarget? _target(Object? saved) {
    if (saved is! Map) return null;
    final page = saved['page'];
    if (page is String) return PageTarget(page, saved['title'] as String? ?? '');
    return switch (saved['view']) {
      'new' => const NewTabTarget(),
      'settings' => const SettingsTarget(),
      'bin' => BinTarget(saved['side'] as String? ?? 'local'),
      'calendar' => const CalendarTarget(),
      'tasks' => const TasksTarget(),
      'changes' when saved['slug'] is String => ChangesTarget(
        saved['slug'] as String,
        saved['name'] as String? ?? '',
      ),
      'issues' => const IssuesTarget(),
      'admin' when saved['repo'] is String => AdminTarget(saved['repo'] as String),
      _ => null,
    };
  }
}
