// What the window asks of app-core. The app talks to `RustBackend`; widget tests give the
// shell an in-memory one. Sides are named as app-core's commands take them: `local`,
// `server`, `space:<slug>` or `shared:<root-slug>`.
import 'dart:convert';
import 'dart:typed_data';

import '../editor/editor_backend.dart';
import '../rust/api/agents.dart';
import '../rust/api/app.dart';
import '../rust/api/diagram.dart' as rust_diagram;
import '../rust/api/files.dart';
import '../rust/api/files.dart' as rust_files show clipboardImage, pdfFirstPage;
import '../rust/api/import.dart';
import '../rust/api/review.dart';
import '../rust/api/review.dart' as rust_review show reviewThreads;
import '../rust/api/saved_views.dart';
import '../rust/api/math.dart' as rust_math;
import '../rust/api/page.dart';
import '../rust/api/page.dart' as rust_page show docOf, markdownOf, pageMarkdown, setProperties;
import '../rust/api/page_links.dart';
import '../rust/api/page_links.dart' as rust_links show embedsPage;
import '../rust/api/settings.dart';
import '../rust/api/share.dart';
import '../rust/api/sharing.dart';
import '../rust/api/spaces.dart';
import '../rust/api/tasks.dart';
import '../rust/api/tree.dart';
import '../rust/api/vaults.dart';
import '../rust/api/views.dart';
import 'device_store.dart';
import 'github_calls.dart';
import 'people_calls.dart';
import 'repo_admin_calls.dart';
import 'spell_calls.dart';
import 'update_calls.dart';

abstract interface class Backend implements EditorBackend {
  // What the window keeps on this device.
  DeviceStore get device;

  // The GitHub Work tier, the repository admin screens, and people and join links.
  GitHubCalls get github;

  RepoAdminCalls get repoAdmin;

  PeopleCalls get people;

  // Spell checking with the device's dictionaries or its own checker.
  SpellCalls get spell;

  // Desktop updates: check, download and install.
  UpdateCalls get updates;

  // Imports the Notion export at `zip` where New page puts pages; again on the same zip
  // resumes. Progress comes as `notion-import-progress` events.
  Future<NotionImportDone> importNotion(String zip);

  // The open vault: its folder, which keys what is kept per vault, whether it is read-only,
  // and what its notices say. Its renames are told once.
  Future<VaultFacts> vaultFacts();

  // Server, Shared with me and the spaces while a server is open, then Local.
  Future<List<SideTree>> pageTrees();

  Future<PageDoc> readPage(String path);

  // Saves `frontmatter` and `body` over `base`, merging writes made since (docs/03 §2).
  Future<SaveOutcome> savePage(String path, NoteBase base, String frontmatter, String body);

  // `frontmatter` with `edits` (key to JSON value, `null` removes); refuses a wrong shape.
  EditedProperties setProperties(String path, String frontmatter, Map<String, Object?> edits);

  // A new Untitled page at the top of `side`; its path.
  Future<String> createPage(String side);

  // A new Untitled page inside `parent`; its path.
  Future<String> createSubPage(String parent);

  // Copies `path` and its sub-pages beside it, titled "<title> (copy)"; the copy's path.
  Future<String> duplicatePage(String path);

  // Today's inbox page, made when new; its path.
  Future<String> openToday();

  // Adds `text` as a line to today's inbox page; that page's path. Empty text is refused.
  Future<String> capture(String text);

  // When `path` last changed and its body's word count, for its menu.
  Future<PageFacts> pageInfo(String path);

  // A top-level page titled `title` from the template at `template`, its placeholders
  // filled; its path.
  Future<String> newFromTemplate(String template, String title);

  // Stores `bytes` (the file `name`) as the cover of `path` still at `rev`; the page now.
  Future<PageDoc> setCover(String path, String rev, String? name, Uint8List bytes);

  // Text shared from another app, as a paragraph at the end of `page`, or of a new page
  // `title` at the top of `side`; that page and its rev.
  Future<SharedPage> shareInto({
    String? page,
    required String side,
    required String title,
    required String text,
    String? subject,
  });

  // Moves `path` inside `parent`, or to the top level of `side` (its own when null).
  Future<PageMoves> movePage(String path, {String? parent, String? side});

  Future<void> binPage(String path);

  Future<List<BinEntry>> bin(String side);

  // Puts a Bin item back; the page's path.
  Future<String> restoreBinned(String side, int id);

  Future<void> forgetBinned(String side, int id);

  // Pages linking to `path`, each with the line holding the link.
  Future<List<LinkingPage>> linkedFrom(String path);

  // Pages naming `path`'s title without linking it, a list at a time from `from`.
  Future<MentionList> mentions(String path, {int from = 0});

  // How many pages Link all would change.
  Future<int> mentioningPageCount(String path);

  // Makes the mention at `start` in `page`, still at `rev`, a link to `target`.
  Future<LinkedChange> linkMention(String page, String rev, int start, String target);

  // Links every unlinked mention of `target` in one write; the pages changed.
  Future<List<LinkedChange>> linkAllMentions(String target);

  // Puts the pages a link changed back, unless they changed since.
  Future<void> undoLinks(List<LinkedChange> pages);

  Future<List<PageVersion>> history(String path);

  Future<void> restoreVersion(String path, String hash);

  // A conflict copy against the note it was kept from (docs/03 §2, Overlap): `removed`
  // lines are the note's (theirs), `added` the copy's (yours).
  Future<List<List<DiffLine>>> compareNotes(String path, String copy);

  // Keep mine: the copy, still at `copyRev`, over the note, still at `rev`, the copy binned;
  // the note after. `STALE_REV` when either changed.
  Future<PageDoc> keepCopy(String path, String rev, String copy, String copyRev);

  // Keep theirs: the copy, still at `copyRev`, binned, the note at `rev` kept.
  Future<void> keepTheirs(String path, String rev, String copy, String copyRev);

  Future<ServerState> serverState();

  Future<ServerState> setServer({required bool enabled, String? url});

  // Whether the server at `url` still needs its first admin, so Settings offers to create one.
  Future<bool> serverNeedsAdmin(String url);

  // Signs this device in at `url`; a wrong email or password changes nothing.
  Future<ServerState> signInToServer({
    required String url,
    required String email,
    required String password,
    required String deviceName,
  });

  // Makes the first admin of the empty server at `url` and signs this device in as them.
  Future<ServerState> createServerAdmin({
    required String url,
    required String name,
    required String email,
    required String password,
    required String deviceName,
  });

  // What the Server side's sync is doing; later changes come as `sync-status` events.
  Future<SyncStatus> syncStatus();

  Future<Account> account();

  // Sets the name others see; the account after.
  Future<Account> renameAccount(String name);

  Future<List<DeviceEntry>> devices();

  // Revoking this device signs out here; the server settings after, else null.
  Future<ServerState?> revokeDevice(String deviceId);

  Future<List<AgentTokenEntry>> agentTokens();

  Future<NewAgentToken> createAgentToken(String name);

  Future<void> revokeAgentToken(String id);

  String get appVersion;

  // Events and dated tasks from `from` to `to` (`YYYY-MM-DD`), and those overdue on `today`.
  Future<CalendarRange> calendar(String from, String to, String today);

  // Ticks a task line on its page still at `rev`; the page's new rev.
  Future<String> setTaskDone(String path, String rev, int line, bool done);

  // Task lines on every open side matching `filter`, open first by due day, undated last.
  Future<TaskList> listTasks(TaskFilter filter);

  // A new open task at the end of `page`, or of today's note when null; the page's path.
  Future<String> addTask(String text, {String? due, String? page});

  // A new event page, its dates written with it; its path.
  Future<String> createEvent({
    required String title,
    required String date,
    String? time,
    String? endTime,
    String? parent,
    required String side,
  });

  // Every calendar page on every open side, with its colour, side, sharing and level.
  Future<List<CalendarInfo>> calendars();

  // A new calendar page in swatch `color`, inside `parent` or at the top of `side`; its path.
  Future<String> createCalendar({
    required String title,
    required String color,
    required String side,
    String? parent,
  });

  // The newest changes to a page and the pages below it; NOT_SYNCED for a Local page.
  Future<List<SpaceChange>> calendarChanges(String path, {String? before});

  // Sets or removes frontmatter keys of the page as it is now; its new rev.
  Future<String> editProperties(String path, List<PropertyEdit> edits);

  // A page's saved views from the file beside it; one that can't be read gives warnings.
  Future<FolderViewSet> folderViews(String path);

  // Writes a page's saved views over the file at `rev` (null for none yet); its new rev.
  Future<String?> saveFolderViews(String path, List<SavedFolderView> views, {String? rev});

  // A page's sub-pages that pass `filters` and hold `search`, in `sorts`' order (by title
  // without), with gallery cards when `previews`.
  Future<ViewRows> viewRows(
    String path, {
    required List<FolderViewFilter> filters,
    required List<FolderViewSort> sorts,
    String search = '',
    bool previews = false,
  });

  // The Share dialog (docs/06 §10): who has access, invites and public links.
  Future<PageAccess> pageAccess(String path);

  Future<SharedWithPerson> sharePage(
    String path, {
    String? user,
    String? email,
    String? name,
    required String level,
  });

  Future<void> unsharePage(String path, String user);

  // What moving `path` to `to` (its Server path after, or `local`) does to its access.
  Future<AccessImpact> shareImpact(String path, String to);

  Future<List<PickPerson>> peopleToPick();

  Future<PageLinkList> pageLinks(String path);

  // A new link with its full address, shown this once and never logged.
  Future<IssuedLink> createLink(String path, NewLink link);

  // The address this device kept for link `id`.
  Future<String> copyLink(String id);

  Future<PublicLink> updateLink(String path, String id, LinkChange change);

  Future<IssuedLink> newLinkCode(String path, String id);

  Future<void> revokeLink(String path, String id);

  // The user's own pages with shares or links, for their badges.
  List<SharedMark> sharedMarks();

  // Spaces (docs/06 §2, §6, §8).
  List<SpaceInfo> spaces();

  Future<SpaceInfo> createSpace(String name);

  Future<List<SpaceMember>> spaceMembers(String slug);

  Future<AddedMember> addSpaceMember(
    String slug, {
    String? user,
    String? email,
    String? name,
    required String role,
  });

  Future<void> setSpaceRole(String slug, String user, String role);

  Future<void> removeSpaceMember(String slug, String user);

  // Makes the Server page and its sub-pages into a new space.
  Future<SpaceInfo> makeSpace(String path, String name);

  // Copies the space under a new Server page, then archives it; that page's path.
  Future<String> spaceToPersonal(String slug);

  Future<List<SpaceChange>> spaceChanges(String slug, {String? before});

  Future<ChangeDiff> spaceChangeDiff(String path, String commit);

  // A space owner's changes: its name, what members' agents may do (`read_write`,
  // `read_only` or `none`), a new owner, and deleting it for everyone.
  Future<void> renameSpace(String slug, String name);

  Future<void> setSpaceAgents(String slug, String agents);

  Future<void> transferSpace(String slug, String user);

  Future<void> deleteSpace(String slug);

  // The vault folders opened on this device, most recent first (docs/03 §5).
  Future<List<KnownVault>> listVaults();

  // Checks a picked folder, kept for `openChosenVault`.
  Future<FolderChoice> checkVaultFolder(String folder);

  // Each switches the open vault; the window starts over after.
  Future<void> openChosenVault();

  Future<void> openKnownVault(String root);

  // Tries again the saved folder that couldn't open at launch.
  Future<void> reopenVault();

  Future<void> forgetVault(String root);

  // Shows the page's file in the system's file manager; desktop only.
  Future<void> revealPage(String path);

  // Opens a github.com page in the browser; a phone throws code UNSUPPORTED.
  Future<void> openGitHubLink(String url);

  // Agent access (docs/02 §6): the local MCP endpoint agents on this device use.
  Future<AgentAccess> agentAccess();

  Future<AgentAccess> setAgentAccess(bool enabled);

  Future<AgentAccess> setAgentPort(int port);

  Future<AgentAccess> newAgentToken();

  Future<String> agentMcpConfig();

  // The space or shared page this device is editing, or null; its members see it.
  void setEditing(String? path);

  // Who else is editing which pages of the space now; later changes come as `presence`
  // events.
  List<PageEditing> spacePresence(String slug);

  // app-core's events (`vault-changed`, `sync-status`, ...), listened to once.
  Stream<AppEvent> get events;

  // Coming back to the window catches up with the server and GitHub.
  void foreground();
}

// app-core through flutter_rust_bridge.
class RustBackend implements Backend {
  RustBackend(this._app, this.device, this.spell)
    : github = RustGitHubCalls(_app),
      repoAdmin = RustRepoAdminCalls(_app),
      people = RustPeopleCalls(_app),
      updates = RustUpdateCalls(_app);

  final CortexApp _app;

  @override
  final DeviceStore device;

  @override
  final GitHubCalls github;

  @override
  final RepoAdminCalls repoAdmin;

  @override
  final PeopleCalls people;

  @override
  final SpellCalls spell;

  @override
  final UpdateCalls updates;

  @override
  Future<NotionImportDone> importNotion(String zip) => _app.importNotion(zip: zip);

  @override
  Future<VaultFacts> vaultFacts() => _app.vaultFacts();

  @override
  Future<List<SideTree>> pageTrees() => _app.pageTrees();

  @override
  Future<PageDoc> readPage(String path) => _app.readPage(path: path);

  @override
  Future<SaveOutcome> savePage(String path, NoteBase base, String frontmatter, String body) =>
      _app.savePage(path: path, base: base, frontmatter: frontmatter, body: body);

  @override
  Future<String> pageMarkdown(String docJson) => rust_page.pageMarkdown(docJson: docJson);

  @override
  EditedProperties setProperties(String path, String frontmatter, Map<String, Object?> edits) =>
      rust_page.setProperties(
        path: path,
        frontmatter: frontmatter,
        edits: [
          for (final MapEntry(:key, :value) in edits.entries)
            PropertyEdit(key: key, valueJson: value == null ? null : jsonEncode(value)),
        ],
      );

  @override
  Future<Attachment> attachment(String page, String src) => _app.attachment(page: page, src: src);

  @override
  rust_math.MathLayout mathLayout(String tex, {required bool display}) =>
      rust_math.mathLayout(tex: tex, display: display);

  @override
  Future<String> mermaidSvg(String source, {required bool dark}) =>
      rust_diagram.renderMermaid(source: source, dark: dark);

  @override
  String markdownOf(String docJson) => rust_page.markdownOf(docJson: docJson);

  @override
  String docOf(String markdown) => rust_page.docOf(markdown: markdown);

  @override
  Future<List<SearchHit>> search(String query) => _app.search(query: query);

  @override
  Future<String> createPage(String side) => _app.createPage(side: side);

  @override
  Future<String> createSubPage(String parent) => _app.createSubPage(parent: parent);

  @override
  Future<String> duplicatePage(String path) => _app.duplicatePage(path: path);

  @override
  Future<String> openToday() => _app.openToday();

  @override
  Future<String> capture(String text) => _app.capture(text: text);

  @override
  Future<PageFacts> pageInfo(String path) => _app.pageInfo(path: path);

  @override
  Future<String> newFromTemplate(String template, String title) =>
      _app.newFromTemplate(template: template, title: title);

  @override
  Future<PageDoc> setCover(String path, String rev, String? name, Uint8List bytes) =>
      _app.setCover(path: path, rev: rev, name: name, bytes: bytes);

  @override
  Future<SharedPage> shareInto({
    String? page,
    required String side,
    required String title,
    required String text,
    String? subject,
  }) => _app.shareInto(page: page, side: side, title: title, text: text, subject: subject);

  @override
  Future<PageMoves> movePage(String path, {String? parent, String? side}) =>
      _app.movePage(path: path, parent: parent, side: side);

  @override
  Future<void> binPage(String path) => _app.binPage(path: path);

  @override
  Future<List<BinEntry>> bin(String side) => _app.bin(side: side);

  @override
  Future<String> restoreBinned(String side, int id) => _app.restoreBinned(side: side, id: id);

  @override
  Future<void> forgetBinned(String side, int id) => _app.forgetBinned(side: side, id: id);

  @override
  Future<List<LinkingPage>> linkedFrom(String path) => _app.linkedFrom(path: path);

  @override
  Future<MentionList> mentions(String path, {int from = 0}) =>
      _app.mentions(path: path, from: from);

  @override
  Future<int> mentioningPageCount(String path) => _app.mentioningPageCount(path: path);

  @override
  Future<LinkedChange> linkMention(String page, String rev, int start, String target) =>
      _app.linkMention(page: page, rev: rev, start: start, target: target);

  @override
  Future<List<LinkedChange>> linkAllMentions(String target) => _app.linkAllMentions(target: target);

  @override
  Future<void> undoLinks(List<LinkedChange> pages) => _app.undoLinks(pages: pages);

  @override
  bool embedsPage(String src) => rust_links.embedsPage(src: src);

  @override
  Future<PageEmbed> pageEmbed(String page, String src, List<String> above) =>
      _app.pageEmbed(page: page, src: src, above: above);

  @override
  Future<String> createNamedPage(String path) => _app.createNamedPage(path: path);

  @override
  Future<String> createTitledSubPage(String parent, String title) =>
      _app.createTitledSubPage(parent: parent, title: title);

  @override
  Future<String> subPagePath(String parent, String title) =>
      _app.subPagePath(parent: parent, title: title);

  @override
  Future<PageDoc> moveBlocks(
    String path,
    String rev, {
    required String body,
    required String blocks,
    required String to,
    String? title,
  }) => _app.moveBlocks(path: path, rev: rev, body: body, blocks: blocks, to: to, title: title);

  @override
  Future<List<PageVersion>> history(String path) => _app.history(path: path);

  @override
  Future<void> restoreVersion(String path, String hash) =>
      _app.restoreVersion(path: path, hash: hash);

  @override
  Future<List<List<DiffLine>>> compareNotes(String path, String copy) =>
      _app.compareNotes(path: path, copy: copy);

  @override
  Future<PageDoc> keepCopy(String path, String rev, String copy, String copyRev) =>
      _app.keepCopy(path: path, rev: rev, copy: copy, copyRev: copyRev);

  @override
  Future<void> keepTheirs(String path, String rev, String copy, String copyRev) =>
      _app.keepTheirs(path: path, rev: rev, copy: copy, copyRev: copyRev);

  @override
  Future<ServerState> serverState() => _app.serverState();

  @override
  Future<SyncStatus> syncStatus() => _app.syncStatus();

  @override
  Future<ServerState> setServer({required bool enabled, String? url}) =>
      _app.setServer(enabled: enabled, url: url);

  @override
  Future<bool> serverNeedsAdmin(String url) => _app.serverNeedsAdmin(server: url);

  @override
  Future<ServerState> signInToServer({
    required String url,
    required String email,
    required String password,
    required String deviceName,
  }) => _app.signInToServer(server: url, email: email, password: password, deviceName: deviceName);

  @override
  Future<ServerState> createServerAdmin({
    required String url,
    required String name,
    required String email,
    required String password,
    required String deviceName,
  }) => _app.createServerAdmin(
    server: url,
    name: name,
    email: email,
    password: password,
    deviceName: deviceName,
  );

  @override
  Future<Account> account() => _app.account();

  @override
  Future<Account> renameAccount(String name) => _app.renameAccount(name: name);

  @override
  Future<List<DeviceEntry>> devices() => _app.devices();

  @override
  Future<ServerState?> revokeDevice(String deviceId) => _app.revokeDevice(deviceId: deviceId);

  @override
  Future<List<AgentTokenEntry>> agentTokens() => _app.agentTokens();

  @override
  Future<NewAgentToken> createAgentToken(String name) => _app.createAgentToken(name: name);

  @override
  Future<void> revokeAgentToken(String id) => _app.revokeAgentToken(id: id);

  @override
  String get appVersion => _app.appVersion();

  @override
  Future<CalendarRange> calendar(String from, String to, String today) =>
      _app.calendar(from: from, to: to, today: today);

  @override
  Future<String> setTaskDone(String path, String rev, int line, bool done) =>
      _app.setTaskDone(path: path, rev: rev, line: line, done: done);

  @override
  Future<TaskList> listTasks(TaskFilter filter) => _app.tasks(filter: filter);

  @override
  Future<String> addTask(String text, {String? due, String? page}) =>
      _app.addTask(text: text, due: due, page: page);

  @override
  Future<String> createEvent({
    required String title,
    required String date,
    String? time,
    String? endTime,
    String? parent,
    required String side,
  }) => _app.createEvent(
    title: title,
    date: date,
    time: time,
    endTime: endTime,
    parent: parent,
    side: side,
  );

  @override
  Future<List<CalendarInfo>> calendars() => _app.calendars();

  @override
  Future<String> createCalendar({
    required String title,
    required String color,
    required String side,
    String? parent,
  }) => _app.createCalendar(title: title, color: color, side: side, parent: parent);

  @override
  Future<List<SpaceChange>> calendarChanges(String path, {String? before}) =>
      _app.calendarChanges(path: path, before: before);

  @override
  Future<String> editProperties(String path, List<PropertyEdit> edits) =>
      _app.editProperties(path: path, edits: edits);

  @override
  Future<FolderViewSet> folderViews(String path) => _app.folderViews(path: path);

  @override
  Future<String?> saveFolderViews(String path, List<SavedFolderView> views, {String? rev}) =>
      _app.saveFolderViews(path: path, views: views, rev: rev);

  @override
  Future<ViewRows> viewRows(
    String path, {
    required List<FolderViewFilter> filters,
    required List<FolderViewSort> sorts,
    String search = '',
    bool previews = false,
  }) =>
      _app.viewRows(path: path, filters: filters, sorts: sorts, search: search, previews: previews);

  @override
  Future<PageAccess> pageAccess(String path) => _app.pageAccess(path: path);

  @override
  Future<SharedWithPerson> sharePage(
    String path, {
    String? user,
    String? email,
    String? name,
    required String level,
  }) => _app.sharePage(path: path, user: user, email: email, name: name, level: level);

  @override
  Future<void> unsharePage(String path, String user) => _app.unsharePage(path: path, user: user);

  @override
  Future<AccessImpact> shareImpact(String path, String to) => _app.shareImpact(path: path, to: to);

  @override
  Future<List<PickPerson>> peopleToPick() => _app.peopleToPick();

  @override
  Future<PageLinkList> pageLinks(String path) => _app.pageLinks(path: path);

  @override
  Future<IssuedLink> createLink(String path, NewLink link) =>
      _app.createLink(path: path, link: link);

  @override
  Future<String> copyLink(String id) => _app.copyLink(id: id);

  @override
  Future<PublicLink> updateLink(String path, String id, LinkChange change) =>
      _app.updateLink(path: path, id: id, change: change);

  @override
  Future<IssuedLink> newLinkCode(String path, String id) => _app.newLinkCode(path: path, id: id);

  @override
  Future<void> revokeLink(String path, String id) => _app.revokeLink(path: path, id: id);

  @override
  List<SharedMark> sharedMarks() => _app.sharedMarks();

  @override
  List<SpaceInfo> spaces() => _app.spaces();

  @override
  Future<SpaceInfo> createSpace(String name) => _app.createSpace(name: name);

  @override
  Future<List<SpaceMember>> spaceMembers(String slug) => _app.spaceMembers(slug: slug);

  @override
  Future<AddedMember> addSpaceMember(
    String slug, {
    String? user,
    String? email,
    String? name,
    required String role,
  }) => _app.addSpaceMember(slug: slug, user: user, email: email, name: name, role: role);

  @override
  Future<void> setSpaceRole(String slug, String user, String role) =>
      _app.setSpaceRole(slug: slug, user: user, role: role);

  @override
  Future<void> removeSpaceMember(String slug, String user) =>
      _app.removeSpaceMember(slug: slug, user: user);

  @override
  Future<SpaceInfo> makeSpace(String path, String name) => _app.makeSpace(path: path, name: name);

  @override
  Future<String> spaceToPersonal(String slug) => _app.spaceToPersonal(slug: slug);

  @override
  Future<List<SpaceChange>> spaceChanges(String slug, {String? before}) =>
      _app.spaceChanges(slug: slug, before: before);

  @override
  Future<ChangeDiff> spaceChangeDiff(String path, String commit) =>
      _app.spaceChangeDiff(path: path, commit: commit);

  @override
  Future<void> renameSpace(String slug, String name) => _app.renameSpace(slug: slug, name: name);

  @override
  Future<void> setSpaceAgents(String slug, String agents) =>
      _app.setSpaceAgents(slug: slug, agents: agents);

  @override
  Future<void> transferSpace(String slug, String user) =>
      _app.transferSpace(slug: slug, user: user);

  @override
  Future<void> deleteSpace(String slug) => _app.deleteSpace(slug: slug);

  @override
  Future<List<KnownVault>> listVaults() => _app.listVaults();

  @override
  Future<FolderChoice> checkVaultFolder(String folder) => _app.checkVaultFolder(folder: folder);

  @override
  Future<void> openChosenVault() => _app.openChosenVault();

  @override
  Future<void> openKnownVault(String root) => _app.openKnownVault(root: root);

  @override
  Future<void> reopenVault() => _app.reopenVault();

  @override
  Future<void> forgetVault(String root) => _app.forgetVault(root: root);

  @override
  Future<void> revealPage(String path) => _app.revealPage(path: path);

  @override
  Future<void> openGitHubLink(String url) => _app.openGithubLink(url: url);

  @override
  Future<AgentAccess> agentAccess() => _app.agentAccess();

  @override
  Future<AgentAccess> setAgentAccess(bool enabled) => _app.setAgentAccess(enabled: enabled);

  @override
  Future<AgentAccess> setAgentPort(int port) => _app.setAgentPort(port: port);

  @override
  Future<AgentAccess> newAgentToken() => _app.newAgentToken();

  @override
  Future<String> agentMcpConfig() => _app.agentMcpConfig();

  @override
  void setEditing(String? path) => _app.setEditing(path: path);

  @override
  List<PageEditing> spacePresence(String slug) => _app.spacePresence(slug: slug);

  @override
  Stream<AppEvent> get events => _app.events();

  @override
  void foreground() => _app.foreground();

  @override
  Future<PdfPage> pdfFirstPage(String file, int width) =>
      rust_files.pdfFirstPage(file: file, width: width);

  @override
  Future<ImportedEmbed> importFile(
    String path,
    String rev, {
    int? at,
    String? name,
    required Uint8List bytes,
  }) => _app.importFile(path: path, rev: rev, at: at, name: name, bytes: bytes);

  @override
  Future<Uint8List?> clipboardImage() => rust_files.clipboardImage();

  @override
  PageRights pageRights(String path) => _app.pageRights(path: path);

  @override
  List<ReviewThread> reviewThreads(String review) => rust_review.reviewThreads(review: review);

  @override
  Future<ThreadAnswer> startThread(String path, String anchor, String text) =>
      _app.startThread(path: path, anchor: anchor, text: text);

  @override
  Future<PageDoc> replyThread(String path, String rev, String id, String text) =>
      _app.replyThread(path: path, rev: rev, id: id, text: text);

  @override
  Future<PageDoc> resolveThread(String path, String rev, String id) =>
      _app.resolveThread(path: path, rev: rev, id: id);

  @override
  Future<PageDoc> acceptChange(String path, String rev, String id) =>
      _app.acceptChange(path: path, rev: rev, id: id);

  @override
  Future<ThreadAnswer> deleteThreadComment(String path, String id, int index) =>
      _app.deleteThreadComment(path: path, id: id, index: index);

  @override
  Future<String?> signedInUser() async => (await serverState()).user;
}

// Words for a failed call: app-core's own, else a plain fallback.
String failureWords(Object error) =>
    error is BridgeError ? error.message : 'Something went wrong. Try again.';

// Whether `error` is GitHub being out of reach.
bool isOffline(Object error) => error is BridgeError && error.code == 'SERVER_OFFLINE';
