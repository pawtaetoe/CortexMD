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
import '../editor/note_saver.dart';
import '../editor/page_changes.dart';
import '../editor/widgets/embed_block.dart';
import '../folder/saved_views.dart';
import '../rust/api/app.dart';
import '../rust/api/import.dart';
import '../rust/api/people.dart';
import '../rust/api/review.dart';
import '../rust/api/settings.dart';
import '../rust/api/share.dart';
import '../rust/api/sharing.dart';
import '../rust/api/spaces.dart';
import '../rust/api/tasks.dart';
import '../rust/api/tree.dart';
import '../rust/api/views.dart';
import '../ui/keys.dart';
import 'agent_review.dart';
import 'appearance.dart';
import 'branches_state.dart';
import 'code_state.dart';
import 'calendar_state.dart';
import 'conflicts.dart';
import 'day_clock.dart';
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
import 'review_state.dart';
import 'runs_state.dart';
import 'section_scope.dart';
import 'settings_part.dart';
import 'sync_watch.dart';
import 'sidebar_search.dart';
import 'sidebar_state.dart';
import 'spelling.dart';
import 'tabs_state.dart';
import 'tasks_state.dart';
import 'updates.dart';
import 'vault_notices.dart';

part 'workspace_commands.dart';
part 'workspace_github.dart';
part 'workspace_pages.dart';
part 'workspace_server.dart';

// Events after which the trees are read again: outside edits, sync opening or closing the
// Server side, and the spaces and shared pages listed again.
const _treeEvents = {'vault-changed', 'sync-status', 'spaces-changed', 'shared-changed'};
// Bursts of events (a sync pulling many pages) read the trees once.
const _treeQuiet = Duration(milliseconds: 150);

abstract class _WorkspaceCore {
  _WorkspaceCore(this.backend)
    : sidebar = SidebarState(backend.device),
      appearance = Appearance(backend.device),
      spelling = Spelling(backend.spell, backend.device),
      recents = Recents(backend.device),
      views = PageViews(backend.device),
      calendar = CalendarState(backend, device: backend.device),
      tasks = TasksState(backend),
      pages = PageStore(backend) {
    spelling.onFailure = notices.error;
    pages.unsaved
      ..onLateSave = _savedLate
      ..onLeftCopy = _leftCopy;
    pages.onReviewWritten = _refreshTreesSoon;
    dayClock.addListener(_dayChanged);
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
  // Today, so Tasks and the calendar move on at midnight while open.
  final dayClock = DayClock();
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
  // The pull requests' Files changed that are open or hold words not sent, by pull request.
  final _reviews = <String, ReviewState>{};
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
  // Saves what was typed before the app closes and asks when it can't, as the app's root does
  // it; false to stay open.
  Future<bool> Function()? mayClose;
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
  // The part of Settings to land on, until the Settings view takes it.
  final settingsPart = ValueNotifier<SettingsPart?>(null);
  // Ask for a new task or event, or share a page, as the shell shows them.
  Future<void> Function()? addTask;
  Future<void> Function()? addEvent;
  Future<void> Function(String path)? shareWith;
  // F6 from the palette, as the shell sets it on a computer.
  void Function()? nextArea;
  // Opens the vault switcher at the folder picker, as the shell shows it on a computer.
  Future<void> Function()? chooseVaultFolder;
  // Whether the user signed in on the server is a guest, who can't make spaces; read once
  // the Server side shows.
  var guest = false;
  var _guestRead = false;
  // The side a page was last moved to the Bin from, which the Bin opens on.
  String? lastBinnedSide;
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
            'Couldn’t save what you typed, so this notes folder stayed open. Your edits '
            'are still there.',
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
    sidebar.loadExpanded(_root);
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
    updates?.showIn(notices, saveFirst: mayClose ?? pages.saveAll);
  }

  void dispose() {
    _events?.cancel();
    dayClock
      ..removeListener(_dayChanged)
      ..dispose();
    links.changes.removeListener(_linksChanged);
    repoLocks.dispose();
    for (final review in _reviews.values) {
      review.dispose();
    }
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
    pages.dispose();
  }

  void _dayChanged() {
    tasks.changed();
    calendar.changed();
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

  // Whether `path` is shared where it is, or can be once moved from This device.
  bool offersShare(String path) => canShare(path) || (sideOf(path) == 'local' && writable(path));

  // Whether the Server side shows, which Local's paths are told apart from by agents.
  bool get serverShown => sidebar.sections.value.any((section) => section.id == 'server');

  // What `waitsToSync` depends on.
  late final Listenable syncChanges = Listenable.merge([sync.view, vaultNotices.unsaved]);

  // Whether what was saved in `path` is only on this device until sync is back online. Not said
  // of a page the server refuses, as being online wouldn't send it.
  bool waitsToSync(String path) =>
      sideOf(path) != 'local' &&
      sync.view.value?.look == SyncLook.offline &&
      !vaultNotices.unsaved.value.any((page) => page.path == path);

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
        return 'You can only view “${space.name}”, so you can read its pages but not change them.';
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
      case 'unsaved-pages':
        vaultNotices.unsavedHeard(event.payload);
      case 'held-removals':
        vaultNotices.heldHeard(event.payload);
      case 'space-removed':
        vaultNotices.spaceRemoved(event.payload);
      case 'presence':
        presence.heard(event.payload);
    }
    if (_treeEvents.contains(event.name)) _refreshTreesSoon();
  }

  void _refreshTreesSoon() {
    _treesSoon?.cancel();
    _treesSoon = Timer(_treeQuiet, refreshTrees);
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

  static Iterable<String> _paths(String payload) {
    final decoded = jsonDecode(payload);
    return decoded is List ? decoded.whereType<String>() : const [];
  }

  // The page's title for notices, or "the page" while it has none.
  String pageName(String path) => sidebar.titleOf(path) ?? 'the page';

  // The name of a page whose text isn't saved: its title as typed, else as listed.
  String unsavedName(String path, String? typed) => typed ?? sidebar.titleOf(path) ?? 'Untitled';

  // Saves what was typed in `page` or its sub-pages; says so and returns false when it can't.
  Future<bool> savedFirst(String page) async {
    if (await pages.saveWithin(page)) return true;
    notices.error(
      'Couldn’t save what you typed in ${pageName(page)}, so nothing changed. Your edits are '
      'still there.',
    );
    return false;
  }

  // Text a page was left with was saved after all, or went to a copy.
  void _savedLate(UnsavedEdit edit, KeptCopy? copy) {
    final name = unsavedName(edit.path, edit.title);
    if (copy == null) return notices.say('Saved “$name”.');
    _sayCopied(name, copy, changed: 'before your text could be saved');
  }

  // A page was left before its notice of a copy could be seen.
  void _leftCopy(String path, String? title, KeptCopy copy) => _sayCopied(
    unsavedName(path, title),
    copy,
    changed: 'while you were typing, and the changes overlapped',
  );

  // `changed` says when the page changed elsewhere, if it is still there. One that isn't may
  // have been moved or deleted here too, while its text was typed.
  void _sayCopied(String name, KeptCopy copy, {required String changed}) => notices.say(
    copy.deleted
        ? '“$name” was moved or deleted. What you typed was kept as a copy.'
        : '“$name” changed elsewhere $changed. Your version was kept as a copy.',
    tone: NoticeTone.error,
    actionLabel: 'Open copy',
    action: () => openPage(copy.path, conflicts.titleOf(copy.path)),
  );

  String _sideName(String side) => sidebar.section(side)?.name ?? side;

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

  // Opens Settings, scrolled to `part` when asked; the view takes the request once it shows.
  void openSettings([SettingsPart? part]) {
    settingsPart.value = part;
    tabs.openView(const SettingsTarget());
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

  // The open page's history panel.
  void openHistory() {
    final path = tabs.currentPath.value;
    if (path != null) history.value = path;
  }

  void reopenTab() {
    if (!tabs.reopen()) notices.say('No closed tabs to reopen.');
  }

  // Made by `_WorkspacePages` and `_WorkspaceCommands`, which the constructor and the
  // conflicts list call before they are mixed in.
  Future<bool> openPage(String path, String title);

  List<PaletteCommand> _commands();
}

// The shell's state and its actions, by concern: pages, servers and spaces, GitHub, and the
// palette's commands.
class Workspace extends _WorkspaceCore
    with _WorkspacePages, _WorkspaceServer, _WorkspaceGitHub, _WorkspaceCommands {
  Workspace(super.backend);
}

// Why a vault made by a newer CortexMD takes no changes (React's READ_ONLY_HINT).
const readOnlyVaultHint =
    'These notes were made by a newer version of CortexMD, so they’re open read-only. '
    'Update CortexMD to make changes.';

// Import from Notion is desktop only (docs/03 §6).
bool get notionImportOffered =>
    defaultTargetPlatform == TargetPlatform.linux ||
    defaultTargetPlatform == TargetPlatform.macOS ||
    defaultTargetPlatform == TargetPlatform.windows;
