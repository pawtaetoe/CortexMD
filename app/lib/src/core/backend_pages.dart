part of 'backend.dart';

// Pages: reading, saving, making, moving, binning, history, conflicts, saved views and links.
abstract interface class PagesBackend {
  // Imports the Notion export at `zip` where New page puts pages; again on the same zip
  // resumes. Progress comes as `notion-import-progress` events.
  Future<NotionImportDone> importNotion(String zip);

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

  // A past version against the page as saved now: `removed` lines are only on the page, `added`
  // only in the version; empty when they match. Writes nothing.
  Future<List<List<DiffLine>>> compareVersion(String path, String hash);

  Future<void> restoreVersion(String path, String hash);

  // A conflict copy against the note it was kept from (docs/03 §2, Overlap): `removed`
  // lines are the note's (theirs), `added` the copy's (yours).
  Future<List<List<DiffLine>>> compareNotes(String path, String copy);

  // Keep mine: the copy, still at `copyRev`, over the note, still at `rev`, the copy binned;
  // the note after. `STALE_REV` when either changed.
  Future<PageDoc> keepCopy(String path, String rev, String copy, String copyRev);

  // Keep theirs: the copy, still at `copyRev`, binned, the note at `rev` kept.
  Future<void> keepTheirs(String path, String rev, String copy, String copyRev);

  // Sets or removes frontmatter keys of the page as it is now; its new rev.
  Future<String> editProperties(String path, List<PropertyEdit> edits);

  // A page's saved views from the file beside it; one that can't be read gives warnings.
  Future<FolderViewSet> folderViews(String path);

  // Writes a page's saved views over the file at `rev` (null for none yet); its new rev.
  Future<String?> saveFolderViews(String path, List<SavedFolderView> views, {String? rev});

  // Adds a property to the sub-pages of the page at `path`, or changes the type or choices of
  // the one by its name, in the views file beside it.
  Future<void> defineProperty(String path, PropertyDefinition property);

  // Renames a property of the page's sub-pages, with every value and view naming it.
  Future<void> renameProperty(String path, {required String from, required String to});

  // Deletes a property of the page's sub-pages, with every value and view mention of it;
  // what was taken, for `restoreProperty`.
  Future<DeletedFolderProperty> deleteProperty(String path, String name);

  Future<void> restoreProperty(String path, DeletedFolderProperty deleted);

  // Why `name` can't name a page's own property beside `others`, or null when it can, by
  // vault-core's rules.
  String? propertyNameProblem(String name, List<String> others);

  // A page's sub-pages that pass `filters` and hold `search`, in `sorts`' order (by title
  // without), with gallery cards when `previews`.
  Future<ViewRows> viewRows(
    String path, {
    required List<FolderViewFilter> filters,
    required List<FolderViewSort> sorts,
    String search = '',
    bool previews = false,
  });

  // Shows the page's file in the system's file manager; desktop only.
  Future<void> revealPage(String path);
}

mixin _RustPages implements Backend {
  CortexApp get _app;

  @override
  Future<NotionImportDone> importNotion(String zip) => _app.importNotion(zip: zip);

  @override
  Future<List<SideTree>> pageTrees() => _app.pageTrees();

  @override
  Future<PageDoc> readPage(String path) => _app.readPage(path: path);

  @override
  Future<SaveOutcome> savePage(String path, NoteBase base, String frontmatter, String body) =>
      _app.savePage(path: path, base: base, frontmatter: frontmatter, body: body);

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
  Future<List<PageVersion>> history(String path) => _app.history(path: path);

  @override
  Future<List<List<DiffLine>>> compareVersion(String path, String hash) =>
      _app.compareVersion(path: path, hash: hash);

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
  Future<String> editProperties(String path, List<PropertyEdit> edits) =>
      _app.editProperties(path: path, edits: edits);

  @override
  Future<FolderViewSet> folderViews(String path) => _app.folderViews(path: path);

  @override
  Future<String?> saveFolderViews(String path, List<SavedFolderView> views, {String? rev}) =>
      _app.saveFolderViews(path: path, views: views, rev: rev);

  @override
  Future<void> defineProperty(String path, PropertyDefinition property) =>
      _app.defineProperty(path: path, property: property);

  @override
  Future<void> renameProperty(String path, {required String from, required String to}) =>
      _app.renameProperty(path: path, from: from, to: to);

  @override
  Future<DeletedFolderProperty> deleteProperty(String path, String name) =>
      _app.deleteProperty(path: path, name: name);

  @override
  Future<void> restoreProperty(String path, DeletedFolderProperty deleted) =>
      _app.restoreProperty(path: path, deleted: deleted);

  @override
  String? propertyNameProblem(String name, List<String> others) =>
      rust_views.propertyNameProblem(name: name, others: others);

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
  Future<void> revealPage(String path) => _app.revealPage(path: path);
}
