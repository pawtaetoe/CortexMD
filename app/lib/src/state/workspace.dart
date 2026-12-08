// The shell's state and its actions: the sidebar's trees, the tabs, the pages read, the
// palette, and app-core's events keeping them current.
import 'dart:async';
import 'dart:convert';

import '../core/backend.dart';
import '../rust/api/app.dart';
import '../rust/api/tree.dart';
import 'page_store.dart';
import 'palette_state.dart';
import 'sidebar_state.dart';
import 'tabs_state.dart';

// Events after which the trees are read again: outside edits, and sync opening or closing
// the Server side.
const _treeEvents = {'vault-changed', 'sync-status'};
// Bursts of events (a sync pulling many pages) read the trees once.
const _treeQuiet = Duration(milliseconds: 150);

class Workspace {
  Workspace(this.backend) : pages = PageStore(backend), palette = PaletteState(backend);

  final Backend backend;
  final sidebar = SidebarState();
  final tabs = TabsState();
  final PageStore pages;
  final PaletteState palette;
  StreamSubscription<AppEvent>? _events;
  Timer? _treesSoon;
  var _opening = 0;

  Future<void> start() {
    _events = backend.events.listen(_heard);
    return refreshTrees();
  }

  void dispose() {
    _events?.cancel();
    _treesSoon?.cancel();
  }

  Future<void> refreshTrees() async {
    try {
      sidebar.showTrees(await backend.pageTrees());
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
  // next is ready (docs/03 §4); a newer open wins.
  Future<void> openPage(String path, String title) async {
    final opening = ++_opening;
    await pages.load(path);
    if (opening != _opening) return;
    tabs.show(PageTarget(path, title));
  }

  // A new Untitled page on `side`, opened.
  Future<String?> newPage(SideKind side) async {
    try {
      final path = await backend.createPage(side);
      await refreshTrees();
      await openPage(path, 'Untitled');
      return null;
    } on Object catch (error) {
      return failureWords(error);
    }
  }

  void openSettings() => tabs.openView(const SettingsTarget());

  void openBin() => tabs.openView(const BinTarget());
}
