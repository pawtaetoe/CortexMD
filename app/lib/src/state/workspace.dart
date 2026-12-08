// The shell's state and its actions: the sidebar's trees, the tabs, the pages read, the
// palette, notices, and app-core's events keeping them current.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/app.dart';
import 'appearance.dart';
import 'notices.dart';
import 'page_paths.dart';
import 'page_store.dart';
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
  final PageStore pages;
  final tabs = TabsState();
  final notices = Notices();
  late final PaletteState palette;
  // The page whose history panel is open, if any.
  final history = ValueNotifier<String?>(null);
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
    recents.load(_root, titles.containsKey);
    tabs.restore(backend.device.read(_tabsKey), titles.containsKey);
    tabs.changes.addListener(_keepTabs);
  }

  void dispose() {
    _events?.cancel();
    _treesSoon?.cancel();
    tabs.changes.removeListener(_keepTabs);
    notices.dispose();
  }

  void _keepTabs() => backend.device.write(_tabsKey, tabs.snapshot());

  // Reads the trees again; rows `moves` shifted slide from where they showed.
  Future<void> refreshTrees({List<MovedPage> moves = const []}) async {
    try {
      sidebar.showTrees(await backend.pageTrees(), moves: moves);
    } on Object catch (error) {
      sidebar.showFailure(failureWords(error));
    }
  }

  void _heard(AppEvent event) {
    if (event.name == 'vault-changed') pages.changed(_paths(event.payload));
    if (_treeEvents.contains(event.name)) {
      _treesSoon?.cancel();
      _treesSoon = Timer(_treeQuiet, refreshTrees);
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

  void _followMoves(List<MovedPage> moves) {
    tabs.followMoves(moves);
    recents.followMoves(moves);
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
