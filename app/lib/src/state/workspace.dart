// The shell's state and its actions: the sidebar's trees, the tabs, the pages read, the
// palette, notices, and app-core's events keeping them current.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../core/backend.dart';
import '../core/incoming_shares.dart';
import '../core/pick_folder.dart';
import '../core/pick_zip.dart';
import '../core/presence.dart';
import '../editor/file_import.dart';
import '../editor/page_changes.dart';
import '../editor/widgets/embed_block.dart';
import '../folder/saved_views.dart';
import '../rust/api/app.dart';
import '../rust/api/import.dart';
import '../rust/api/people.dart';
import '../rust/api/review.dart';
import '../rust/api/sharing.dart';
import '../rust/api/spaces.dart';
import '../rust/api/tasks.dart';
import '../rust/api/tree.dart';
import '../rust/api/views.dart';
import 'agent_review.dart';
import 'appearance.dart';
import 'branches_state.dart';
import 'code_state.dart';
import 'calendar_state.dart';
import 'conflicts.dart';
import 'github_links.dart';
import 'repo_locks.dart';
import 'issues_state.dart';
import 'notices.dart';
import 'page_actions.dart';
import 'page_paths.dart';
import 'heading_folds.dart';
import 'page_fonts.dart';
import 'page_store.dart';
import 'page_views.dart';
import 'palette_state.dart';
import 'phone_nav.dart';
import 'pins.dart';
import 'presence_state.dart';
import 'pulls_state.dart';
import 'recents.dart';
import 'runs_state.dart';
import 'section_scope.dart';
import 'sync_watch.dart';
import 'sidebar_search.dart';
import 'sidebar_state.dart';
import 'spelling.dart';
import 'tabs_state.dart';
import 'tasks_state.dart';
import 'updates.dart';
import 'vault_notices.dart';

// Events after which the trees are read again: outside edits, sync opening or closing the
// Server side, and the spaces and shared pages listed again.
const _treeEvents = {'vault-changed', 'sync-status', 'spaces-changed', 'shared-changed'};
// Bursts of events (a sync pulling many pages) read the trees once.
const _treeQuiet = Duration(milliseconds: 150);

class Workspace {
  Workspace(this.backend)
    : sidebar = SidebarState(backend.device),
      appearance = Appearance(backend.device),
      spelling = Spelling(backend.spell, backend.device),
      recents = Recents(backend.device),
      views = PageViews(backend.device),
      calendar = CalendarState(backend, device: backend.device),
      tasks = TasksState(backend),
      pages = PageStore(backend) {
    spelling.onFailure = notices.error;
    tabs.listedTitle = sidebar.titleOf;
    tabs.currentPath.addListener(_revealOpenPage);
    // Made now, so it hears the first words typed.
    pageSearch = SidebarSearch(backend, sidebar.filter);
    palette = PaletteState(
      backend,
      commands: _commands,
      recents: () => recents.latest(tabs.currentPath.value),
      placeOf: sidebar.placeOf,
    );
  }

  final Backend backend;
  final SidebarState sidebar;
  // The sidebar's full-text search over what its search box holds.
  late final SidebarSearch pageSearch;
  final Appearance appearance;
  final Spelling spelling;
  final Recents recents;
  // Which pages show as a Table, Kanban, Gallery or List, and which saved view is open.
  final PageViews views;
  late final openViews = OpenViews(backend.device);
  // Pages' own fonts and text sizes.
  late final pageFonts = PageFonts(backend.device, appearance);
  // Pages' folded headings.
  late final headingFolds = HeadingFolds(backend.device);
  // Pages pinned to the top of the sidebar.
  late final pins = Pins(backend.device);
  // The Server side's sync, for the mark beside its heading.
  late final sync = SyncWatch(backend.syncStatus);
  // Conflict copies and Compare with original….
  late final conflicts = Conflicts(
    sidebar: sidebar,
    pages: pages,
    notices: notices,
    writable: (path) => writable(path) && !lockedByVault(path),
    open: openPage,
    binned: _copyBinned,
  );
  final CalendarState calendar;
  final TasksState tasks;
  final PageStore pages;
  // The repositories each section links, which the sidebar's GitHub group and Issues read.
  late final links = GitHubLinks(backend.github, backend.repoAdmin, spaces, _relistSpaces);
  // Which repositories take writes now; the rest are read-only until unlocked.
  late final repoLocks = RepoLocks(backend.github);
  // The linked repositories the locks were last read for.
  var _lockedFor = '';
  // Each section's Issues, made when first asked for.
  final _issues = <String, IssuesState>{};
  // Each section's Pull requests, Branches and CI runs, by kind and section.
  final _lists = <String, SectionList<Object?>>{};
  // Each section's Code tab, over its Branches.
  final _codes = <String, CodeState>{};
  final tabs = TabsState();
  final notices = Notices();
  late final vaultNotices = VaultNotices(backend.device);
  late final PaletteState palette;
  // The phone's bottom bar.
  late final phoneNav = PhoneNav(tabs, palette);
  // The page whose history panel is open, if any.
  final history = ValueNotifier<String?>(null);
  // The spaces as the server last listed them.
  final spaces = ValueNotifier<List<SpaceInfo>>(const []);
  // Who else is editing the spaces' pages, and which one this device edits.
  late final presence = PresenceState(backend.spacePresence, backend.setEditing);
  // Make into a space…'s progress: pages copied and in all; null while none runs.
  final spaceProgress = ValueNotifier<(int, int)?>(null);
  // Import from Notion's progress, as Make into a space…'s.
  final notionProgress = ValueNotifier<(int, int)?>(null);
  // Picks the Notion export; tests give their own.
  Future<String?> Function() pickZip = pickNotionZip;
  // Picks a folder to open as a vault; tests give their own.
  Future<String?> Function() pickFolder = pickVaultFolder;
  // Starts the window over on the vault now open, as the app's root does it.
  Future<void> Function()? restart;
  // Desktop updates, kept by the app's root across vaults; null on a phone and in tests.
  UpdateController? updates;
  // What other apps share in, from the phone's share sheet; tests give their own.
  Stream<IncomingShare> Function() shares = incomingShares;
  // Whether the person at a phone passed its biometric or device-credential prompt, before
  // the repository admin screens unlock. Desktop never locks, so it never asks.
  Future<bool> Function() confirmPresence = Platform.isAndroid || Platform.isIOS
      ? confirmPresenceOnPhone
      : () async => false;
  // A join link waiting for the Join sheet.
  final joinLink = ValueNotifier<JoinLink?>(null);
  // The vault was made by a newer CortexMD, so it opened read-only (docs/05 §3).
  final vaultReadOnly = ValueNotifier<bool>(false);
  // The user's shared pages by path, for their sidebar marks.
  final sharedMarks = ValueNotifier<Map<String, SharedMark>>(const {});
  // Paths changed outside the app (sync, agents), for the views over them.
  final _vaultChanges = StreamController<List<String>>.broadcast();
  // Asks before something that can't be undone, as the shell shows it.
  Future<bool> Function(String title, String body, String action)? askFirst;
  // Asks where a page moves to (Move to…), as the shell shows it.
  Future<void> Function(String path)? pickMoveTarget;
  // Asks the title of a page made from a template, as the shell shows it.
  Future<void> Function(String template, String title)? nameFromTemplate;
  // Opens the vault switcher at the folder picker, as the shell shows it on a computer.
  Future<void> Function()? chooseVaultFolder;
  // Whether the user signed in on the server is a guest, who can't make spaces; read once
  // the Server side shows.
  var guest = false;
  var _guestRead = false;
  StreamSubscription<AppEvent>? _events;
  Timer? _treesSoon;
  String? _root;
  var _opening = 0;

  String get _tabsKey => 'tabs:${_root ?? ''}';

  // The open vault's folder name, as the vault switcher shows it.
  String get vaultName {
    final parts = (_root ?? '').split(RegExp(r'[\\/]')).where((part) => part.isNotEmpty);
    return parts.isEmpty ? 'CortexMD' : parts.last;
  }

  // Switches vaults with `open`, what was typed saved first, then starts the window over.
  // Throws when the edits couldn't be saved or `open` fails; nothing changed then.
  Future<void> switchVault(Future<void> Function() open) async {
    if (!await pages.saveAll()) {
      throw const BridgeError(
        code: 'NOT_SAVED',
        message:
            'Couldn’t save what you typed, so this vault stayed open. Your edits are still '
            'there.',
      );
    }
    await open();
    await restart?.call();
  }

  // Reads the trees, then restores the tabs and recents kept for this vault.
  Future<void> start() async {
    _events = backend.events.listen(_heard);
    EmbedLookups.vaultOpened();
    // The dictionary opens on a bridge worker while the trees are read.
    unawaited(spelling.start());
    try {
      final facts = await backend.vaultFacts();
      _root = facts.root;
      vaultReadOnly.value = facts.readOnly;
      vaultNotices.opened(facts, vaultName);
    } on Object catch (error) {
      debugPrint('Couldn’t tell which vault is open: ${failureWords(error)}');
    }
    await refreshTrees();
    final titles = sidebar.pageTitles;
    views.load(_root);
    openViews.load(_root);
    pageFonts.load(_root);
    headingFolds.load(_root);
    pins.load(_root);
    calendar.list.load(_root);
    unawaited(calendar.list.refresh());
    spelling.loadIgnored(_root);
    recents.load(_root, titles.containsKey);
    tabs.restore(backend.device.read(_tabsKey), titles.containsKey);
    tabs.changes.addListener(_keepTabs);
    _takeJoinLink();
    links.changes.addListener(_linksChanged);
    unawaited(links.read());
    unawaited(repoLocks.read());
    updates?.showIn(notices, saveFirst: pages.saveAll);
  }

  void dispose() {
    _events?.cancel();
    links.changes.removeListener(_linksChanged);
    repoLocks.dispose();
    _treesSoon?.cancel();
    presence.editingHere(null);
    tabs.changes.removeListener(_keepTabs);
    tabs.currentPath.removeListener(_revealOpenPage);
    phoneNav.dispose();
    notices.dispose();
    vaultNotices.dispose();
    calendar.dispose();
    spelling.dispose();
    tasks.dispose();
    pageSearch.dispose();
    _vaultChanges.close();
  }

  Stream<List<String>> get vaultChanges => _vaultChanges.stream;

  void _keepTabs() => backend.device.write(_tabsKey, tabs.snapshot());

  // However a page comes to show (a link, a crumb, a search, a tab, Back), the tree unfolds
  // to its row.
  void _revealOpenPage() {
    final open = tabs.currentPath.value;
    if (open != null) sidebar.revealPage(open);
  }

  // Reads the trees again; rows `moves` shifted slide from where they showed.
  Future<void> refreshTrees({List<MovedPage> moves = const []}) async {
    try {
      final trees = await backend.pageTrees();
      sidebar.showTrees(
        vaultReadOnly.value ? trees.map(_lockedLocal).toList() : trees,
        moves: moves,
      );
    } on Object catch (error) {
      sidebar.showFailure(failureWords(error));
    }
    _relistSpaces();
    presence.spacesListed(spaces.value);
    final marks = {for (final mark in backend.sharedMarks()) mark.path: mark};
    if (!mapEquals(marks, sharedMarks.value)) sharedMarks.value = marks;
    if (sidebar.section('server') != null) {
      unawaited(sync.ask());
      if (!_guestRead) await _readGuest();
    }
  }

  Future<void> _readGuest() async {
    try {
      guest = (await backend.account()).guest;
      _guestRead = true;
    } on Object catch (error) {
      // Read again with the trees; the server checks again when a space is made.
      debugPrint('Couldn’t read the account: ${failureWords(error)}');
    }
  }

  // A conflict copy a keep moved to the Bin: its tabs close and its pin goes.
  Future<void> _copyBinned(String copy) async {
    tabs.closeWithin(copy);
    recents.forget(copy);
    pins.forget(copy);
    await refreshTrees();
  }

  // Whether pages may be made, moved or binned on the side of `path`.
  bool writable(String path) => sidebar.section(sideOf(path))?.writable ?? false;

  // Whether the Server side shows, which Local's paths are told apart from by agents.
  bool get serverShown => sidebar.sections.value.any((section) => section.id == 'server');

  // Whether `path` is a page of a vault opened read-only, which its own rights don't say.
  bool lockedByVault(String path) => vaultReadOnly.value && sideOf(path) == 'local';

  // Why the page at `path` can't be changed, in words; null when it can.
  String? readOnlyReason(String path) {
    if (lockedByVault(path)) return readOnlyVaultHint;
    final side = sideOf(path);
    if (side.startsWith('space:')) {
      final space = spaceOf(side);
      if (space == null) return null;
      if (space.archived) {
        return '“${space.name}” is archived, so its pages can be read but not changed.';
      }
      if (space.role == 'viewer') {
        return 'You’re a viewer in “${space.name}”, so you can read its pages but not change them.';
      }
      return null;
    }
    if (side.startsWith('shared:')) {
      return switch (backend.pageRights(path).access) {
        EditAccess.read => 'This page was shared with you to read, so you can’t change it.',
        EditAccess.comment =>
          'This page was shared with you to comment on, so you can’t change its text.',
        EditAccess.edit => null,
      };
    }
    return null;
  }

  // The Local side as the trees list it, taking no changes.
  SideTree _lockedLocal(SideTree tree) => tree.id != 'local'
      ? tree
      : SideTree(
          id: tree.id,
          kind: tree.kind,
          name: tree.name,
          badge: tree.badge,
          archived: tree.archived,
          sharer: tree.sharer,
          writable: false,
          rows: tree.rows,
        );

  void _heard(AppEvent event) {
    switch (event.name) {
      case 'vault-changed':
        final paths = _paths(event.payload).toList();
        pages.changed(paths);
        EmbedLookups.vaultChanged();
        PageChanges.changed(paths);
        _vaultChanges.add(paths);
        calendar.changed();
        tasks.changed();
      case 'make-space-progress':
        spaceProgress.value = _progress(event.payload) ?? spaceProgress.value;
      case 'notion-import-progress':
        notionProgress.value = _progress(event.payload) ?? notionProgress.value;
      case 'github-changed':
        unawaited(repoLocks.read());
        for (final issues in _issues.values) {
          issues.mirrorChanged();
        }
        for (final pulls in _lists.values.whereType<PullsState>()) {
          pulls.mirrorChanged();
        }
      case 'github-status':
        for (final issues in _issues.values) {
          issues.statusHeard(event.payload);
        }
      case 'join-link':
        _takeJoinLink();
      case 'sync-status':
        sync.heard(event.payload);
      case 'space-removed':
        vaultNotices.spaceRemoved(event.payload);
      case 'presence':
        presence.heard(event.payload);
    }
    if (_treeEvents.contains(event.name)) {
      _treesSoon?.cancel();
      _treesSoon = Timer(_treeQuiet, refreshTrees);
    }
  }

  // A progress event's `{ done, total }`.
  static (int, int)? _progress(String payload) {
    final decoded = jsonDecode(payload);
    if (decoded is Map && decoded['done'] is int && decoded['total'] is int) {
      return (decoded['done'] as int, decoded['total'] as int);
    }
    return null;
  }

  // A link opened from another app waits for the Join sheet; one that can't be used says why.
  void _takeJoinLink() {
    try {
      final link = backend.people.takeJoinLink();
      if (link != null) joinLink.value = link;
    } on Object catch (error) {
      notices.error(failureWords(error));
    }
  }

  // A link pasted into Settings opens the Join sheet; throws when it isn't one.
  void offerJoin(String text) => joinLink.value = backend.people.readJoinLink(text);

  // Sets the password the link allows and signs in at its server once the user confirmed;
  // the sheet shows a failure.
  Future<void> join(JoinLink link, String password, String deviceName) async {
    await backend.people.joinServer(link.server, link.code, password, deviceName);
    joinLink.value = null;
    await refreshTrees();
    notices.say(
      link.reset
          ? 'Password changed. You’re signed in to ${link.host}.'
          : 'Joined ${link.host}. Its pages show in the sidebar.',
    );
  }

  // Import from Notion… (docs/03 §6): picks the export, follows its progress, then opens the
  // import page. Importing the same zip again picks up where it stopped.
  Future<void> importFromNotion() async {
    if (notionProgress.value != null) {
      notices.say('An import from Notion is already running.');
      return;
    }
    final zip = await pickZip();
    if (zip == null) return;
    notionProgress.value = (0, 0);
    try {
      final done = await backend.importNotion(zip);
      await refreshTrees();
      await openPage(done.page, sidebar.titleOf(done.page) ?? 'Notion import');
      notices.say(_importedWords(done));
    } on Object catch (error) {
      notices.error(
        'Couldn’t import from Notion. ${failureWords(error)} Import the same zip again to '
        'pick up where it stopped.',
      );
    } finally {
      notionProgress.value = null;
    }
  }

  static String _importedWords(NotionImportDone done) {
    final skipped = done.unresolved + done.unsupported + done.leftOut;
    final pages = done.pages == 1 ? '1 page' : '${done.pages} pages';
    return skipped == 0
        ? 'Imported $pages from Notion.'
        : 'Imported $pages from Notion. The import page lists what didn’t come across.';
  }

  static Iterable<String> _paths(String payload) {
    final decoded = jsonDecode(payload);
    return decoded is List ? decoded.whereType<String>() : const [];
  }

  // Opens a task's page with the caret on its line, here or in a new tab.
  Future<void> openTask(TaskItem task, [OpenIn where = OpenIn.here]) {
    pages.reveal.value = (path: task.path, words: task.text);
    return openPageIn(task.path, task.title, where);
  }

  // Opens the page in the active tab once it is read, so the last view stays until the
  // next is ready (docs/03 §4); a newer open wins. Its section unfolds.
  Future<void> openPage(String path, String title) async {
    final opening = ++_opening;
    sidebar.reveal(path);
    await pages.load(path);
    if (opening != _opening) return;
    phoneNav.beforePageOpens();
    tabs.show(PageTarget(path, title));
    recents.opened(path, title);
  }

  // Back in the active tab, to the page or view it showed before; a page is read first, as
  // opening one does, and a newer open wins.
  Future<void> goBack() => _travel(tabs.backTarget, tabs.back);

  Future<void> goForward() => _travel(tabs.forwardTarget, tabs.forward);

  Future<void> _travel(TabTarget? to, bool Function() go) async {
    if (to == null) return;
    final opening = ++_opening;
    if (to is PageTarget) await pages.load(to.path);
    if (opening == _opening) go();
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

  // The templates, by title: pages under the root `templates/` folder in any case, on either
  // side (React's isTemplate).
  List<(String, String)> get templates => [
    for (final MapEntry(key: path, value: title) in sidebar.pageTitles.entries)
      if (plainPath(path).toLowerCase().startsWith('templates/')) (path, title),
  ]..sort((a, b) => a.$2.toLowerCase().compareTo(b.$2.toLowerCase()));

  // A page made from `template` and titled `title`, its placeholders filled, then opened;
  // throws for the naming dialog to say why it wasn't made.
  Future<void> newFromTemplate(String template, String title) async {
    final path = await backend.newFromTemplate(template, title);
    await refreshTrees();
    await openPage(path, sidebar.titleOf(path) ?? (title.isEmpty ? 'Untitled' : title));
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

  // Quick capture (docs/03 §5): adds `text` to today's inbox page, then opens it. Throws
  // for the sheet to say why it wasn't saved.
  Future<void> capture(String text) async {
    final path = await backend.capture(text);
    await refreshTrees();
    pages.changed([path]);
    await openPage(path, sidebar.titleOf(path) ?? 'Today');
  }

  // What another app shared, at the end of `page` or in a new page `title` where New page
  // puts them; its pictures go in after the text, then the page opens. True once saved.
  Future<bool> takeShare(IncomingShare share, {String? page, required String title}) async {
    try {
      final shared = await backend.shareInto(
        page: page,
        side: defaultSide,
        title: title,
        text: share.text,
        subject: share.subject,
      );
      var rev = shared.rev;
      for (final image in share.images) {
        final name = image.name ?? 'the picture';
        if (await image.size() > maxAttachmentBytes) {
          throw StateError('“$name” is larger than 100 MB, the most a file can be.');
        }
        final imported = await backend.importFile(
          shared.path,
          rev,
          name: image.name,
          bytes: await image.read(),
        );
        rev = imported.page.note.rev;
      }
      await refreshTrees();
      await openPage(shared.path, sidebar.titleOf(shared.path) ?? title);
      notices.say('Saved to “${sidebar.titleOf(shared.path) ?? title}”.');
      return true;
    } on StateError catch (error) {
      notices.error('Couldn’t save what was shared. ${error.message}');
    } on Object catch (error) {
      notices.error('Couldn’t save what was shared. ${failureWords(error)}');
    }
    return false;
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
    // The new parent unfolds, so the page stays in sight.
    if (parent != null) sidebar.unfold(parent, show: false);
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
    openViews.followMoves(moves);
    pageFonts.followMoves(moves);
    headingFolds.followMoves(moves);
    pins.followMoves(moves);
    calendar.list.followMoves(moves);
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

  // One calendar on its own (`CalendarList.myEvents` for My events), in a tab named for it.
  void openCalendarOnly(String key) =>
      tabs.openView(CalendarTarget(only: key, name: calendar.list.titleOf(key)));

  Future<void> setCalendarColour(CalendarInfo info, String color) async {
    try {
      await calendar.list.setColour(info, color);
    } on Object catch (error) {
      notices.error('Couldn’t change the colour of ${info.title}. ${failureWords(error)}');
    }
  }

  void openTasks() => tabs.openView(const TasksTarget());

  void openChanges(SpaceInfo space) => tabs.openView(ChangesTarget(space.slug, space.name));

  void openSettings() => tabs.openView(const SettingsTarget());

  // The Issues of `section`, made on first asking.
  IssuesState issuesOf(String section) => _issues.putIfAbsent(
    section,
    () => IssuesState(backend.github, section, () => links.of(section), backend.device),
  );

  // What the sidebar calls `section`.
  String _sectionName(String section) =>
      sidebar.section(section)?.name ?? spaceOf(section)?.name ?? 'Local';

  // Opens `section`'s Issues in its own tab, as a Board or a List when `board` says.
  void openIssues([String section = localSection, bool? board]) {
    if (board != null) issuesOf(section).showMode(board ? IssuesMode.board : IssuesMode.list);
    tabs.openView(IssuesTarget(section, _sectionName(section)));
  }

  void openAdmin(String repo) => tabs.openView(AdminTarget(repo));

  T _listOf<T extends SectionList<Object?>>(String kind, String section, T Function() make) =>
      _lists.putIfAbsent('$kind:$section', make) as T;

  // `section`'s Pull requests, Branches and CI runs, made on first asking.
  PullsState pullsOf(String section) =>
      _listOf('pulls', section, () => PullsState(backend.github, section, () => links.of(section)));

  BranchesState branchesOf(String section) => _listOf(
    'branches',
    section,
    () => BranchesState(backend.github, section, () => links.of(section)),
  );

  RunsState runsOf(String section) =>
      _listOf('runs', section, () => RunsState(backend.github, section, () => links.of(section)));

  void openPulls(String section) => tabs.openView(PullsTarget(section, _sectionName(section)));

  CodeState codeOf(String section) =>
      _codes.putIfAbsent(section, () => CodeState(branchesOf(section)));

  // Opens `section`'s Code at the strip's `item`, else where it was left.
  void openCode(String section, [CodeItem? item]) {
    final code = codeOf(section);
    if (item != null) code.item.value = item;
    code.adopted = true;
    tabs.openView(CodeTarget(section, _sectionName(section), code.item.value));
  }

  void openRuns(String section) => tabs.openView(RunsTarget(section, _sectionName(section)));

  // `run`'s jobs and logs in `section`'s run tab.
  void openRun(String section, String repo, int run, [String? workflow]) =>
      tabs.openView(RunDetailTarget(section, _sectionName(section), repo, run, workflow));

  // `section`'s Pull requests with `pull` open beside the list.
  void openPull(String section, String pull) {
    pullsOf(section).show(pull);
    openPulls(section);
  }

  // Opens a github.com page in the browser; where that can't be, copies its link instead.
  Future<void> openOnGitHub(String url) async {
    try {
      await backend.openGitHubLink(url);
    } on BridgeError catch (error) {
      if (error.code != 'UNSUPPORTED') {
        notices.error(error.message);
        return;
      }
      await Clipboard.setData(ClipboardData(text: url));
      notices.say('Link copied. Paste it into your browser to open it.');
    }
  }

  void _relistSpaces() => spaces.value = backend.spaces();

  void _linksChanged() {
    for (final issues in _issues.values) {
      issues.linksChanged();
    }
    for (final list in _lists.values) {
      list.linksChanged();
    }
    // The spaces fire on every tree read, so the locks are read only for a new set.
    final repos = {for (final (_, repos) in links.linked) ...repos}.join(',');
    if (repos != _lockedFor) {
      _lockedFor = repos;
      unawaited(repoLocks.read());
    }
  }

  // The token or the link set Settings changed: the sidebar and any open views read again.
  Future<void> githubSettingsChanged() async {
    await links.read();
    unawaited(repoLocks.read());
    for (final issues in _issues.values) {
      issues.tokenChanged();
    }
    for (final list in _lists.values) {
      list.tokenChanged();
    }
  }

  // Links `repos` to `section`; throws the words of what refuses it, for the picker to show.
  Future<void> linkRepos(String section, List<String> repos) async {
    await links.link(section, repos);
    notices.say('Linked ${repos.join(', ')} to ${_sectionName(section)}.');
  }

  Future<void> unlinkRepo(String section, String repo) async {
    try {
      await links.unlink(section, repo);
      notices.say('Unlinked $repo from ${_sectionName(section)}.');
    } on Object catch (error) {
      notices.error('Couldn’t unlink $repo. ${failureWords(error)}');
    }
  }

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
      PaletteCommand(
        'tasks',
        'Open Tasks',
        () async => openTasks(),
        keywords: const ['todo', 'to-do', 'checklist', 'due'],
      ),
      PaletteCommand('settings', 'Open Settings', () async => openSettings()),
      // GitHub's views show for the sections that link a repository.
      for (final (section, _) in links.linked)
        PaletteCommand(
          'issues-$section',
          'Open Issues: ${_sectionName(section)}',
          () async => openIssues(section),
          keywords: const ['github', 'board'],
        ),
      for (final (section, _) in links.linked) ...[
        PaletteCommand(
          'pulls-$section',
          'Open Pull requests: ${_sectionName(section)}',
          () async => openPulls(section),
          keywords: const ['github', 'pr', 'review', 'merge'],
        ),
        PaletteCommand(
          'code-$section',
          'Open Code: ${_sectionName(section)}',
          () async => openCode(section),
          keywords: const ['github', 'git', 'files', 'commits', 'branches', 'releases', 'tags'],
        ),
        PaletteCommand(
          'runs-$section',
          'Open CI runs: ${_sectionName(section)}',
          () async => openRuns(section),
          keywords: const ['github', 'actions', 'builds', 'workflows'],
        ),
      ],
      for (final repo in {for (final (_, repos) in links.linked) ...repos})
        PaletteCommand(
          'manage-$repo',
          'Manage repository $repo',
          () async => openAdmin(repo),
          keywords: const ['github', 'admin'],
        ),
      if (notionImportOffered)
        PaletteCommand(
          'notion-import',
          'Import from Notion…',
          importFromNotion,
          keywords: const ['zip', 'export'],
        ),
      PaletteCommand('bin', 'Open Bin', () async => openBin(), keywords: const ['trash']),
      if (tabs.currentPath.value != null)
        PaletteCommand('history', 'Open history', () async => openHistory()),
      if (tabs.currentPath.value case final open?
          when writable(open) && !isSharedRoot(open) && pickMoveTarget != null)
        PaletteCommand(
          'move',
          'Move page to…',
          () => pickMoveTarget!(open),
          keywords: const ['parent', 'nest', 'organize', 'organise'],
        ),
      if (tabs.currentPath.value case final open? when canRequestReview(open))
        for (final mode in ReviewMode.values)
          PaletteCommand(
            'review-${mode.value}',
            'Request agent review: ${mode.label.toLowerCase()}',
            () => requestAgentReview(open, mode),
            keywords: mode.keywords,
            hint: mode.hint,
          ),
      // The open page's other views, as its menu offers them.
      if (tabs.currentPath.value case final open?)
        for (final mode in PageMode.values)
          if (mode != views.of(open).value)
            PaletteCommand(
              'view-${mode.name}',
              'Show as ${pageViewName(mode).toLowerCase()}',
              () async => views.set(open, mode),
              keywords: const ['view', 'table', 'kanban', 'board', 'gallery', 'list', 'database'],
              hint: _viewHints[mode]!,
            ),
      if (sides.length > 1)
        for (final section in sides)
          PaletteCommand(
            'side-${section.id}',
            'Switch to ${section.name}',
            () async => sidebar.showOnly(section.id),
            keywords: const ['side'],
          ),
      // A computer's only: a phone's vault is the app's own folder.
      if (chooseVaultFolder case final choose?)
        PaletteCommand(
          'open-vault',
          'Open notes folder…',
          choose,
          keywords: const ['vault', 'notes', 'folder', 'switch'],
        ),
      // Nothing is made in a vault opened read-only.
      if (nameFromTemplate case final name? when !vaultReadOnly.value)
        for (final (path, title) in templates)
          PaletteCommand(
            'template:$path',
            'New from template: $title',
            () => name(path, title),
            keywords: const ['new', 'template', 'create', 'page'],
            hint: serverShown
                ? 'A new page from this template, in ${sidebar.section(sideOf(path))?.name ?? 'This device'}'
                : 'A new page from this template, its placeholders filled',
          ),
    ];
  }
}

// What each view command does, as React's palette says it.
const _viewHints = {
  PageMode.document: 'Show this page as a document again',
  PageMode.table: 'Show the pages inside this one as a table',
  PageMode.kanban: 'Show the pages inside this one as a board by status',
  PageMode.gallery: 'Show the pages inside this one as cards',
  PageMode.list: 'Show the pages inside this one as a list',
};

// Why a vault made by a newer CortexMD takes no changes (React's READ_ONLY_HINT).
const readOnlyVaultHint =
    'This vault was made by a newer version of CortexMD, so it’s open read-only. '
    'Update CortexMD to make changes.';

// Import from Notion is desktop only (docs/03 §6).
bool get notionImportOffered =>
    defaultTargetPlatform == TargetPlatform.linux ||
    defaultTargetPlatform == TargetPlatform.macOS ||
    defaultTargetPlatform == TargetPlatform.windows;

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
