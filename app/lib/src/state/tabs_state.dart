// Browser-style tabs (docs/03 §4 item 10). The list changes only when tabs open, close or
// move; what a tab shows is its own listenable, so opening a page in a tab rebuilds that
// tab alone.
import 'package:flutter/foundation.dart';

import '../rust/api/app.dart';
import 'page_paths.dart';

// The Local section's id, which tabs saved before sections had links default to.
const localSection = 'local';

// What a tab shows.
@immutable
sealed class TabTarget {
  const TabTarget();

  // Whether a tab showing `other` is the one `openView` retargets to this view.
  bool sharesTab(TabTarget other) => other.runtimeType == runtimeType;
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

// The Calendar, or with `only` (a calendar's path, or My events' key) one calendar on its
// own, which `name` titles the tab with. Each calendar has its own tab.
class CalendarTarget extends TabTarget {
  const CalendarTarget({this.only, this.name});

  final String? only;
  final String? name;

  @override
  bool sharesTab(TabTarget other) => other is CalendarTarget && other.only == only;

  @override
  bool operator ==(Object other) =>
      other is CalendarTarget && other.only == only && other.name == name;

  @override
  int get hashCode => Object.hash(only, name);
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

// A view of one sidebar section's GitHub repositories (`local` or `space:<slug>`); its name
// titles the tab. Each section has its own tab of each kind, so two sections' Issues can be
// open at once.
sealed class SectionTarget extends TabTarget {
  const SectionTarget(this.section, this.name);

  final String section;
  final String name;

  @override
  bool sharesTab(TabTarget other) =>
      other is SectionTarget && other.runtimeType == runtimeType && other.section == section;

  @override
  bool operator ==(Object other) =>
      other is SectionTarget && other.runtimeType == runtimeType && other.section == section;

  @override
  int get hashCode => Object.hash(runtimeType, section);
}

// A section's Issues and Board.
class IssuesTarget extends SectionTarget {
  const IssuesTarget([super.section = localSection, super.name = 'Local']);
}

class PullsTarget extends SectionTarget {
  const PullsTarget([super.section = localSection, super.name = 'Local']);
}

// What a Code tab's strip can show.
enum CodeItem {
  files('Files'),
  commits('Commits'),
  branches('Branches'),
  releases('Releases & tags');

  const CodeItem(this.label);

  final String label;
}

// A section's Code: Files, Commits, Branches and Releases & tags in one tab. `item` is the
// strip's choice the tab opens at; the tab itself is the section's one, whatever the item.
class CodeTarget extends SectionTarget {
  const CodeTarget([
    super.section = localSection,
    super.name = 'Local',
    this.item = CodeItem.files,
  ]);

  final CodeItem item;
}

class RunsTarget extends SectionTarget {
  const RunsTarget([super.section = localSection, super.name = 'Local']);
}

// One CI run's jobs and logs. A section has one open at a time: another run retargets its tab.
class RunDetailTarget extends SectionTarget {
  const RunDetailTarget(super.section, super.name, this.repo, this.run, [this.workflow]);

  final String repo;
  final int run;
  // The workflow's name, for the tab's title; null when the list gave none.
  final String? workflow;

  @override
  bool operator ==(Object other) =>
      other is RunDetailTarget &&
      other.section == section &&
      other.repo == repo &&
      other.run == run;

  @override
  int get hashCode => Object.hash(runtimeType, section, repo, run);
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
  // What the tab showed before and after, nearest last; in memory only.
  final back = <TabTarget>[];
  final forward = <TabTarget>[];
}

// Closed tabs kept for reopening, in memory only.
const _reopenable = 10;
// How far back a tab can go.
const _historyCap = 50;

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
  // Whether the active tab has somewhere to go back or forward to.
  final canGoBack = ValueNotifier<bool>(false);
  final canGoForward = ValueNotifier<bool>(false);
  // Fires on any change worth keeping: tabs opened, closed, moved, switched or retargeted.
  final changes = ValueNotifier<int>(0);
  // The name the page list gives the page at a path, so a tab, its page and the sidebar
  // call it one thing; null while the page isn't listed.
  String? Function(String path)? listedTitle;
  final _closed = <(int, TabTarget)>[];
  var _nextId = 0;
  TabEntry? _active;
  // The tab opened behind last since the active one changed, which the next goes after.
  TabEntry? _lastBehind;

  void _changed() => changes.value++;

  TabTarget _named(TabTarget target) {
    if (target is! PageTarget) return target;
    final name = listedTitle?.call(target.path);
    return name == null || name == target.title ? target : PageTarget(target.path, name);
  }

  TabEntry _make(TabTarget target) {
    final entry = TabEntry(_nextId++, _named(target));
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
    _syncHistory();
  }

  void _syncHistory() {
    canGoBack.value = active.back.isNotEmpty;
    canGoForward.value = active.forward.isNotEmpty;
  }

  static void _remember(List<TabTarget> history, TabTarget target) {
    history.add(target);
    if (history.length > _historyCap) history.removeAt(0);
  }

  // Shows `target` in the active tab, which can go back to what it showed; the same page
  // again, as renamed, just replaces it.
  void show(TabTarget target) {
    final entry = active;
    final from = entry.target.value;
    final next = _named(target);
    if (next == from) return;
    if (from is! PageTarget || next is! PageTarget || from.path != next.path) {
      _remember(entry.back, from);
      entry.forward.clear();
    }
    entry.target.value = next;
  }

  // What Back and Forward would show, if anything.
  TabTarget? get backTarget => active.back.lastOrNull;

  TabTarget? get forwardTarget => active.forward.lastOrNull;

  // Shows what the active tab showed before; false when there is nothing.
  bool back() => _travel(active.back, active.forward);

  // Shows what Back left; false when there is nothing.
  bool forward() => _travel(active.forward, active.back);

  bool _travel(List<TabTarget> from, List<TabTarget> to) {
    if (from.isEmpty) return false;
    final entry = active;
    _remember(to, entry.target.value);
    entry.target.value = from.removeLast();
    _syncHistory();
    return true;
  }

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
    final open = tabs.value.where((tab) => target.sharesTab(tab.target.value));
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
    for (final tab in tabs.value) {
      tab.back.removeWhere(gone);
      tab.forward.removeWhere(gone);
    }
    _syncHistory();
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
    TabTarget moved(TabTarget target) =>
        target is PageTarget ? PageTarget(movedPath(target.path, moves), target.title) : target;
    for (final tab in tabs.value) {
      for (final history in [tab.back, tab.forward]) {
        history.replaceRange(0, history.length, history.map(moved).toList());
      }
      tab.target.value = moved(tab.target.value);
    }
    for (final (at, (where, target)) in _closed.indexed) {
      _closed[at] = (where, moved(target));
    }
  }

  // The tabs as kept on the device: their pages and views and which is active.
  Map<String, Object?> snapshot() => {
    'active': tabs.value.indexOf(active),
    'tabs': [for (final tab in tabs.value) _saved(tab.target.value)],
  };

  // Restores kept tabs, leaving out pages `exists` no longer finds; one New tab with none.
  // If the active tab's page is gone, its neighbour is active, as when closing it: the last
  // kept tab before it, else the first after.
  void restore(Object? kept, bool Function(String path) exists) {
    if (kept is! Map) return;
    final saved = kept['tabs'];
    if (saved is! List) return;
    final wanted = kept['active'];
    final targets = <TabTarget>[];
    var active = 0;
    for (final (at, entry) in saved.indexed) {
      final target = _target(entry);
      if (target == null || (target is PageTarget && !exists(target.path))) continue;
      if (wanted is int && at <= wanted) active = targets.length;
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
    CalendarTarget(:final only, :final name) => {'view': 'calendar', 'only': ?only, 'name': ?name},
    TasksTarget() => {'view': 'tasks'},
    ChangesTarget(:final slug, :final name) => {'view': 'changes', 'slug': slug, 'name': name},
    SectionTarget(:final section, :final name) => {
      'view': switch (target) {
        IssuesTarget() => 'issues',
        PullsTarget() => 'pulls',
        CodeTarget() => 'code',
        RunsTarget() => 'runs',
        RunDetailTarget() => 'run',
      },
      'section': section,
      'name': name,
      if (target is RunDetailTarget) ...{
        'repo': target.repo,
        'run': target.run,
        'workflow': target.workflow,
      },
      if (target is CodeTarget) 'item': target.item.name,
    },
    AdminTarget(:final repo) => {'view': 'admin', 'repo': repo},
  };

  static String _sectionOf(Map<Object?, Object?> saved) =>
      saved['section'] as String? ?? localSection;

  static String _nameOf(Map<Object?, Object?> saved) => saved['name'] as String? ?? 'Local';

  static TabTarget? _target(Object? saved) {
    if (saved is! Map) return null;
    final page = saved['page'];
    if (page is String) return PageTarget(page, saved['title'] as String? ?? '');
    return switch (saved['view']) {
      'new' => const NewTabTarget(),
      'settings' => const SettingsTarget(),
      'bin' => BinTarget(saved['side'] as String? ?? 'local'),
      'calendar' => CalendarTarget(only: saved['only'] as String?, name: saved['name'] as String?),
      'tasks' => const TasksTarget(),
      'changes' when saved['slug'] is String => ChangesTarget(
        saved['slug'] as String,
        saved['name'] as String? ?? '',
      ),
      // Saves from before sections had links name none: those were Local's.
      'issues' => IssuesTarget(_sectionOf(saved), _nameOf(saved)),
      'pulls' => PullsTarget(_sectionOf(saved), _nameOf(saved)),
      'code' => CodeTarget(
        _sectionOf(saved),
        _nameOf(saved),
        CodeItem.values.asNameMap()[saved['item']] ?? CodeItem.files,
      ),
      // Branches was a tab of its own before Code held it.
      'branches' => CodeTarget(_sectionOf(saved), _nameOf(saved), CodeItem.branches),
      'runs' => RunsTarget(_sectionOf(saved), _nameOf(saved)),
      'run' when saved['repo'] is String && saved['run'] is int => RunDetailTarget(
        _sectionOf(saved),
        _nameOf(saved),
        saved['repo'] as String,
        saved['run'] as int,
        saved['workflow'] as String?,
      ),
      'admin' when saved['repo'] is String => AdminTarget(saved['repo'] as String),
      _ => null,
    };
  }
}
