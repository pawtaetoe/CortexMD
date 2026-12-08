// The shell's state and its actions: the sidebar's trees, the tabs, the pages read, the
// palette, notices, and app-core's events keeping them current.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/app.dart';
import '../rust/api/sharing.dart';
import '../rust/api/spaces.dart';
import 'appearance.dart';
import 'calendar_state.dart';
import 'notices.dart';
import 'page_paths.dart';
import 'page_store.dart';
import 'page_views.dart';
import 'palette_state.dart';
import 'recents.dart';
import 'sidebar_state.dart';
import 'tabs_state.dart';

// Events after which the trees are read again: outside edits, sync opening or closing the
// Server side, and the spaces and shared pages listed again.
const _treeEvents = {'vault-changed', 'sync-status', 'spaces-changed', 'shared-changed'};
// Bursts of events (a sync pulling many pages) read the trees once.
const _treeQuiet = Duration(milliseconds: 150);

class Workspace {
  Workspace(this.backend)
    : sidebar = SidebarState(backend.device),
      appearance = Appearance(backend.device),
      recents = Recents(backend.device),
      views = PageViews(backend.device),
      calendar = CalendarState(backend),
      pages = PageStore(backend) {
    palette = PaletteState(
      backend,
      commands: _commands,
      recents: () => recents.latest(tabs.currentPath.value),
    );
  }

  final Backend backend;
  final SidebarState sidebar;
  final Appearance appearance;
  final Recents recents;
  // Which pages show as a Table or Kanban.
  final PageViews views;
  final CalendarState calendar;
  final PageStore pages;
  final tabs = TabsState();
  final notices = Notices();
  late final PaletteState palette;
  // The page whose history panel is open, if any.
  final history = ValueNotifier<String?>(null);
  // The spaces as the server last listed them.
  final spaces = ValueNotifier<List<SpaceInfo>>(const []);
  // Make into a space…'s progress: pages copied and in all; null while none runs.
  final spaceProgress = ValueNotifier<(int, int)?>(null);
  // Paths changed outside the app (sync, agents), for the views over them.
  final _vaultChanges = StreamController<List<String>>.broadcast();
  // Asks before something that can't be undone, as the shell shows it.
  Future<bool> Function(String title, String body, String action)? askFirst;
  StreamSubscription<AppEvent>? _events;
  Timer? _treesSoon;
  String? _root;
  var _opening = 0;

  String get _tabsKey => 'tabs:${_root ?? ''}';

  // Reads the trees, then restores the tabs and recents kept for this vault.
  Future<void> start() async {
    _events = backend.events.listen(_heard);
    try {
      _root = await backend.vaultRoot();
    } on Object catch (error) {
      debugPrint('Couldn’t tell which vault is open: ${failureWords(error)}');
    }
    await refreshTrees();
    final titles = sidebar.pageTitles;
    views.load(_root);
    recents.load(_root, titles.containsKey);
    tabs.restore(backend.device.read(_tabsKey), titles.containsKey);
    tabs.changes.addListener(_keepTabs);
  }

  void dispose() {
    _events?.cancel();
    _treesSoon?.cancel();
    tabs.changes.removeListener(_keepTabs);
    notices.dispose();
    calendar.dispose();
    _vaultChanges.close();
  }

  Stream<List<String>> get vaultChanges => _vaultChanges.stream;

  void _keepTabs() => backend.device.write(_tabsKey, tabs.snapshot());

  // Reads the trees again; rows `moves` shifted slide from where they showed.
  Future<void> refreshTrees({List<MovedPage> moves = const []}) async {
    try {
      sidebar.showTrees(await backend.pageTrees(), moves: moves);
    } on Object catch (error) {
      sidebar.showFailure(failureWords(error));
    }
    spaces.value = backend.spaces();
  }

  void _heard(AppEvent event) {
    if (event.name == 'vault-changed') {
      final paths = _paths(event.payload).toList();
      pages.changed(paths);
      _vaultChanges.add(paths);
      calendar.changed();
    }
    if (event.name == 'make-space-progress') _progressed(event.payload);
    if (_treeEvents.contains(event.name)) {
      _treesSoon?.cancel();
      _treesSoon = Timer(_treeQuiet, refreshTrees);
    }
  }

  void _progressed(String payload) {
    final decoded = jsonDecode(payload);
    if (decoded is Map && decoded['done'] is int && decoded['total'] is int) {
      spaceProgress.value = (decoded['done'] as int, decoded['total'] as int);
    }
  }

  static Iterable<String> _paths(String payload) {
    final decoded = jsonDecode(payload);
    return decoded is List ? decoded.whereType<String>() : const [];
  }

  // Opens the page in the active tab once it is read, so the last view stays until the
  // next is ready (docs/03 §4); a newer open wins. Its section unfolds.
  Future<void> openPage(String path, String title) async {
    final opening = ++_opening;
    sidebar.reveal(path);
    await pages.load(path);
    if (opening != _opening) return;
    tabs.show(PageTarget(path, title));
    recents.opened(path, title);
  }

  // The side New page uses: the first shown, Server while a server is open.
  String get defaultSide => sidebar.sections.value.firstOrNull?.id ?? 'local';

  // A new Untitled page on `side`, opened.
  Future<void> newPage([String? side]) async {
    try {
      final path = await backend.createPage(side ?? defaultSide);
      await refreshTrees();
      await openPage(path, 'Untitled');
    } on Object catch (error) {
      notices.error('Couldn’t make a page. ${failureWords(error)}');
    }
  }

  // Today's inbox page, made when new (docs/03 §4 item 7).
  Future<void> openToday() async {
    try {
      final path = await backend.openToday();
      await refreshTrees();
      await openPage(path, sidebar.titleOf(path) ?? 'Today');
    } on Object catch (error) {
      notices.error('Couldn’t open Today. ${failureWords(error)}');
    }
  }

  String _title(String path) => sidebar.titleOf(path) ?? 'the page';

  String _sideName(String side) => sidebar.section(side)?.name ?? side;

  // Moves `page` inside `parent`, or to the top level of `side`; says what it did with Undo
  // (docs/03 §4, Moving Across).
  Future<void> movePage(String page, {String? parent, String? side}) async {
    if (!canMoveTo(page, parent, side)) return;
    final title = _title(page);
    final where = parent != null
        ? 'inside ${_title(parent)}'
        : side != null && side != sideOf(page)
        ? 'to ${_sideName(side)}'
        : 'to the top level';
    if (!await _accessKept(page, parent: parent, side: side)) return;
    final PageMoves moved;
    try {
      moved = await backend.movePage(page, parent: parent, side: side);
    } on Object catch (error) {
      notices.error('Couldn’t move $title. ${failureWords(error)}');
      return;
    }
    if (moved.moves.isEmpty) return;
    _followMoves(moved.moves);
    await refreshTrees(moves: moved.moves);
    final now = movedPath(page, moved.moves);
    notices.say('Moved $title $where.', actionLabel: 'Undo', action: () => _undoMove(page, now));
    if (moved.notice != null) notices.error(moved.notice!);
  }

  // Before a Server page moves where its access changes (under another shared page, or to
  // Local), says who loses and gains it and which links stop, and asks (docs/06 §10).
  Future<bool> _accessKept(String page, {String? parent, String? side}) async {
    if (sideOf(page) != 'server') return true;
    final name = page.replaceFirst('server:', '').split('/').last;
    final to = parent != null && sideOf(parent) == 'server'
        ? '${parent.replaceFirst(RegExp(r'\.md$'), '')}/$name'
        : parent == null && (side ?? 'server') == 'server'
        ? 'server:$name'
        : 'local';
    final AccessImpact impact;
    try {
      impact = await backend.shareImpact(page, to);
    } on Object catch (error) {
      // The move itself still says why it can't go, if it can't.
      debugPrint('Couldn’t preview who keeps access: ${failureWords(error)}');
      return true;
    }
    final words = impactWords(impact);
    if (words == null) return true;
    final ask = askFirst;
    return ask == null || await ask('Move ${_title(page)}?', words, 'Move');
  }

  void _followMoves(List<MovedPage> moves) {
    tabs.followMoves(moves);
    recents.followMoves(moves);
    views.followMoves(moves);
  }

  // A move within a side moves back; one across sides brings the source back from its
  // side's Bin and bins the copy.
  Future<void> _undoMove(String from, String now) async {
    final side = sideOf(from);
    try {
      if (side == sideOf(now)) {
        final back = await backend.movePage(now, parent: parentOf(from), side: side);
        _followMoves(back.moves);
        await refreshTrees(moves: back.moves);
      } else {
        final binned = await backend.bin(side);
        final source = binned.where((item) => item.path == from).firstOrNull;
        if (source == null) {
          notices.error('Couldn’t undo the move: the page isn’t in the ${_sideName(side)} Bin.');
          return;
        }
        final restored = await backend.restoreBinned(side, source.id);
        await backend.binPage(now);
        final back = [MovedPage(from: now, to: restored)];
        _followMoves(back);
        await refreshTrees(moves: back);
      }
      notices.say('Moved ${_title(from)} back.');
    } on Object catch (error) {
      notices.error('Couldn’t undo the move. ${failureWords(error)}');
    }
  }

  // Puts a Bin item back and offers to open it.
  Future<bool> restoreFromBin(String side, BinEntry item) async {
    try {
      final path = await backend.restoreBinned(side, item.id);
      await refreshTrees();
      notices.say(
        'Restored ${item.title}.',
        actionLabel: 'Open',
        action: () => openPage(path, item.title),
      );
      return true;
    } on Object catch (error) {
      notices.error('Couldn’t restore ${item.title}. ${failureWords(error)}');
      return false;
    }
  }

  Future<bool> deleteForever(String side, BinEntry item) async {
    try {
      await backend.forgetBinned(side, item.id);
      notices.say('Deleted ${item.title} for good.');
      return true;
    } on Object catch (error) {
      notices.error('Couldn’t delete ${item.title}. ${failureWords(error)}');
      return false;
    }
  }

  // Writes a past version back as a new one, so the current text stays in history.
  Future<bool> restoreVersion(String path, PageVersion version, String when) async {
    try {
      await backend.restoreVersion(path, version.hash);
      await pages.retry(path);
      notices.say('Restored the version from $when.');
      return true;
    } on Object catch (error) {
      notices.error('Couldn’t restore that version. ${failureWords(error)}');
      return false;
    }
  }

  // Makes a space and opens its section; its slug, or null when it failed (said).
  Future<String?> createSpace(String name) async {
    try {
      final space = await backend.createSpace(name);
      await refreshTrees();
      notices.say('Made the space ${space.name}.');
      return space.slug;
    } on Object catch (error) {
      notices.error('Couldn’t make the space. ${failureWords(error)}');
      return null;
    }
  }

  // Makes the Server page and its sub-pages into a new space, following its progress.
  Future<bool> makeSpace(String path, String name) async {
    spaceProgress.value = (0, 0);
    try {
      final space = await backend.makeSpace(path, name);
      await refreshTrees();
      notices.say('Made ${_title(path)} into the space ${space.name}.');
      return true;
    } on Object catch (error) {
      notices.error('Couldn’t make ${_title(path)} into a space. ${failureWords(error)}');
      return false;
    } finally {
      spaceProgress.value = null;
    }
  }

  // Moves back to personal: copies the space under a Server page, then archives it.
  Future<void> spaceToPersonal(SpaceInfo space) async {
    try {
      final path = await backend.spaceToPersonal(space.slug);
      await refreshTrees();
      notices.say(
        'Moved ${space.name} back to personal and archived the space.',
        actionLabel: 'Open',
        action: () => openPage(path, sidebar.titleOf(path) ?? space.name),
      );
    } on Object catch (error) {
      notices.error('Couldn’t move ${space.name} back. ${failureWords(error)}');
    }
  }

  SpaceInfo? spaceOf(String sectionId) =>
      spaces.value.where((space) => 'space:${space.slug}' == sectionId).firstOrNull;

  void openCalendar() => tabs.openView(const CalendarTarget());

  void openChanges(SpaceInfo space) => tabs.openView(ChangesTarget(space.slug, space.name));

  void openSettings() => tabs.openView(const SettingsTarget());

  void openBin([String side = 'local']) => tabs.openView(BinTarget(side));

  // The open page's history panel.
  void openHistory() {
    final path = tabs.currentPath.value;
    if (path != null) history.value = path;
  }

  void reopenTab() {
    if (!tabs.reopen()) notices.say('No closed tabs to reopen.');
  }

  List<PaletteCommand> _commands() {
    final sections = sidebar.sections.value;
    final sides = sections.where((section) => section.id == 'server' || section.id == 'local');
    return [
      PaletteCommand('new-page', 'New page', newPage, keywords: const ['create', 'add']),
      PaletteCommand('today', 'Open Today', openToday, keywords: const ['daily', 'journal']),
      PaletteCommand(
        'calendar',
        'Open Calendar',
        () async => openCalendar(),
        keywords: const ['events', 'agenda', 'dates'],
      ),
      PaletteCommand('settings', 'Open Settings', () async => openSettings()),
      PaletteCommand('bin', 'Open Bin', () async => openBin(), keywords: const ['trash']),
      if (tabs.currentPath.value != null)
        PaletteCommand('history', 'Open history', () async => openHistory()),
      if (sides.length > 1)
        for (final section in sides)
          PaletteCommand(
            'side-${section.id}',
            'Switch to ${section.name}',
            () async => sidebar.showOnly(section.id),
            keywords: const ['side'],
          ),
    ];
  }
}

String _names(List<String> people) => switch (people) {
  [final one] => one,
  [final one, final two] => '$one and $two',
  _ => '${people.take(people.length - 1).join(', ')} and ${people.last}',
};

// What a move does to a page's access, in words; null when it changes nothing.
String? impactWords(AccessImpact impact) {
  final lines = [
    if (impact.losing.isNotEmpty) '${_names(impact.losing)} will lose access.',
    if (impact.gaining.isNotEmpty) '${_names(impact.gaining)} will gain access.',
    if (impact.links == 1) 'Its public link will stop working.',
    if (impact.links > 1) 'Its ${impact.links} public links will stop working.',
  ];
  return lines.isEmpty ? null : lines.join(' ');
}
