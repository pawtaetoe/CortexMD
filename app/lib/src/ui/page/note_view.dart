// An open page: its title, then its body in the block editor (lib/src/editor), saved as
// it is edited, then the pages linking to it and naming it. The header (title and save line)
// is a part in page_header.dart, and the loading and failed views are one in page_loading.dart.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart';
import '../../editor/editor_controller.dart';
import '../../editor/file_import.dart';
import '../../editor/model/document.dart';
import '../../editor/model/edits.dart';
import '../../editor/model/selection.dart';
import '../../editor/note_saver.dart';
import '../../editor/page_blocks.dart';
import '../../editor/review.dart';
import '../../editor/spell/speller.dart';
import '../../editor/widgets/editor_view.dart';
import '../../editor/web_images.dart';
import '../../editor/widgets/inline_look.dart';
import '../../editor/widgets/web_pictures.dart';
import '../../rust/api/page.dart';
import '../../rust/api/review.dart';
import '../../state/conflicts.dart';
import '../../state/notices.dart';
import '../../state/page_links.dart';
import '../../state/page_paths.dart';
import '../../state/page_store.dart';
import '../../state/property_schema.dart';
import '../../state/sub_pages.dart';
import '../../state/tabs_state.dart';
import '../keys.dart';
import '../kit/app_icons.dart';
import '../layout.dart';
import '../kit/pressable.dart';
import '../title_morph.dart';
import '../kit/tokens.dart';
import 'conflict_compare.dart';
import 'conflict_notices.dart';
import 'hands_line.dart';
import 'page_art.dart';
import 'page_links_footer.dart';
import 'property_bar.dart';
import 'sub_pages_list.dart';

part 'page_header.dart';
part 'page_loading.dart';

class NoteView extends StatelessWidget {
  const NoteView({
    super.key,
    required this.path,
    required this.title,
    required this.pages,
    required this.backend,
    this.spelling,
    this.onOpenPage,
    this.onOpenWebLink,
    this.notices,
    this.vaultChanges,
    this.around,
    this.readOnly = false,
    this.conflicts,
    this.syncWait,
  });

  final String path;
  // The title the sidebar or search listed, until the page's own is read.
  final String title;
  final PageStore pages;
  final Backend backend;
  // Checks the page's spelling; none leaves it unchecked.
  final SpellSource? spelling;
  // Opens a page a link in this one points to, here or in a new tab.
  final void Function(String path, String title, OpenIn where)? onOpenPage;
  final void Function(String url)? onOpenWebLink;
  // Where Link it and Link all say what they did, with Undo.
  final Notices? notices;
  // Paths changed outside the app, which read the page's links again.
  final Stream<List<String>>? vaultChanges;
  // What the editor's page menus and heading folds need from the app.
  final PagesAround? around;
  // Shown as it is, whatever its own rights say: its vault opened read-only.
  final bool readOnly;
  // Conflict copies, for the notices above the page and Compare.
  final Conflicts? conflicts;
  // For the save line, so it doesn't sound synced while offline.
  final SyncWait? syncWait;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<PageState>(
      valueListenable: pages.watch(path),
      builder: (context, state, _) => switch (state) {
        PageLoaded(:final doc) => PageBody(
          key: ValueKey(path),
          doc: doc,
          listedTitle: title,
          backend: backend,
          pages: pages,
          spelling: spelling,
          onOpenPage: onOpenPage,
          onOpenWebLink: onOpenWebLink,
          notices: notices,
          vaultChanges: vaultChanges,
          around: around,
          readOnly: readOnly,
          conflicts: conflicts,
          syncWait: syncWait,
        ),
        PageLoading() => _PageSkeleton(title: title),
        PageFailed(:final words) => _PageFailed(
          title: title,
          words: words,
          onRetry: () => pages.retry(path),
        ),
      },
    );
  }
}

// The page's title and editor; public so render-scope tests can count its rebuilds. It
// builds once per page: another app's change to the page reaches the editor through
// `didUpdateWidget` rather than a rebuild.
class PageBody extends StatefulWidget {
  const PageBody({
    super.key,
    required this.doc,
    required this.listedTitle,
    required this.backend,
    required this.pages,
    this.spelling,
    this.onOpenPage,
    this.onOpenWebLink,
    this.notices,
    this.vaultChanges,
    this.around,
    this.readOnly = false,
    this.conflicts,
    this.syncWait,
  });

  final PageDoc doc;
  final String listedTitle;
  final Backend backend;
  final PageStore pages;
  final SpellSource? spelling;
  final void Function(String path, String title, OpenIn where)? onOpenPage;
  final void Function(String url)? onOpenWebLink;
  final Notices? notices;
  final Stream<List<String>>? vaultChanges;
  final PagesAround? around;
  final bool readOnly;
  final Conflicts? conflicts;
  final SyncWait? syncWait;

  @override
  State<PageBody> createState() => _PageBodyState();
}

class _PageBodyState extends State<PageBody> {
  late final EditorController _editor;
  late final NoteSaver _saver;
  late final PageReview _review;
  late final WebImages _webImages;
  late final FileImport? _files;
  late final ValueNotifier<String> _title;
  late final PageLinks _links;
  late final SubPages _subPages;
  late final Hands _hands;
  // The properties the page's parent gives its sub-pages; none at the top level.
  PropertySchema? _schema;
  StreamSubscription<List<String>>? _schemaChanges;
  late final Widget _view;
  final _hovered = ValueNotifier(false);

  @override
  void initState() {
    super.initState();
    final doc = widget.doc;
    final backend = widget.backend;
    final rights = backend.pageRights(doc.path);
    final around = widget.around;
    _editor = EditorController(
      document: EditorDocument.fromJson((jsonDecode(doc.docJson) as Map).cast<String, Object?>()),
      backend: backend,
      look: const NoteInlineLook(),
      pagePath: doc.path,
      onOpenPage: widget.onOpenPage,
      onOpenWebLink: widget.onOpenWebLink,
      access: widget.readOnly ? EditAccess.read : rights.access,
      spelling: widget.spelling,
      folded: around?.folds.of(doc.path).value ?? const [],
      onFolded: around == null ? null : (keys) => around.folds.set(doc.path, keys),
    );
    _saver = NoteSaver(
      path: doc.path,
      page: doc,
      backend: backend,
      editor: _editor,
      onSaved: widget.pages.saved,
    );
    // The sidebar counts the page's open agent threads again.
    final pages = widget.pages;
    _saver.review.addListener(() => pages.onReviewWritten?.call());
    final kept = widget.pages.unsaved.take(doc.path);
    if (kept != null) _saver.resume(kept);
    _review = PageReview(
      backend: backend,
      path: doc.path,
      rights: rights,
      review: _saver.review,
      write: _saver.exclusive,
      shared: othersReach(doc.path, backend.sharedMarks()),
    );
    final editable = _editor.editable;
    final files = editable
        ? FileImport(backend: backend, path: doc.path, editor: _editor, write: _saver.exclusive)
        : null;
    _files = files;
    _editor
      ..onEdited = _saver.schedule
      ..onComposed = _saver.landHeld
      ..review = _review
      ..pasteFile = files?.paste
      ..insertContent = files?.inserted
      ..chooseFiles = files == null ? null : (() => unawaited(files.choose()))
      ..pages = editable
          ? PageBlocks(
              backend: backend,
              path: doc.path,
              editor: _editor,
              write: _saver.exclusive,
              around: around,
              notices: widget.notices,
            )
          : null;
    _webImages = WebImages(_editor, backend.webImages);
    _editor.webImages = _webImages;
    _title = ValueNotifier(kept?.title ?? doc.title ?? widget.listedTitle);
    widget.pages.unsaved.opens(_saver);
    final parent = parentOf(doc.path);
    if (parent != null) {
      final schema = PropertySchema(backend, parent);
      _schema = schema;
      unawaited(schema.load());
      _schemaChanges = widget.vaultChanges?.listen(schema.changed);
      widget.pages.showsSchema(doc.path, schema);
    }
    _links = PageLinks(backend: backend, path: doc.path, vaultChanges: widget.vaultChanges);
    _subPages = SubPages(backend: backend, path: doc.path, vaultChanges: widget.vaultChanges);
    unawaited(_subPages.load());
    _editor.subPages = _subPages;
    _hands = Hands(backend, doc.path);
    void openHere(String path, String title, {bool middle = false}) =>
        widget.onOpenPage?.call(path, title, clickIntent(middle: middle));
    _view = EditorView(
      editor: _editor,
      files: _files,
      underLines: SubPagesList(subPages: _subPages, editor: _editor, onOpenPage: openHere),
      footer: PageLinksFooter(links: _links, onOpenPage: openHere),
      header: _Header(
        path: doc.path,
        title: _title,
        renaming: widget.pages.renaming,
        saving: _saver.state,
        syncWait: widget.syncWait,
        editable: editable,
        onTitle: (title) => _saver.setProperty('title', title.trim().isEmpty ? null : title),
        onEnter: _toFirstLine,
        hovered: _hovered,
        art: PageArt(
          path: doc.path,
          saver: _saver,
          backend: backend,
          editable: editable,
          hovered: _hovered,
        ),
        hands: _hands,
        // Shown as they are where the page can't be edited.
        properties: IgnorePointer(
          ignoring: !editable,
          child: PropertyBar(
            saver: _saver,
            editable: editable,
            asked: widget.pages.propertyAsked,
            notices: widget.notices,
            schema: _schema,
            folder: parent == null ? '' : fileNameOf(parent),
          ),
        ),
        notices: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _conflictNotices(editable),
            WebImagesBar(images: _webImages),
          ],
        ),
      ),
    );
    widget.pages.reveal.addListener(_revealAsked);
    widget.conflicts?.asked.addListener(_compareAsked);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _revealAsked();
      _compareAsked();
    });
  }

  // A save that went to a copy, and, on a copy, the page it was kept from.
  Widget _conflictNotices(bool editable) {
    final path = widget.doc.path;
    final conflicts = widget.conflicts;
    final copyOf = conflicts?.copyOf(path);
    final original = copyOf?.original;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        CopyNotice(
          copy: _saver.copy,
          onOpenCopy: _openCopy,
          onCompare: editable ? _compare : null,
          onDismiss: _copyDealtWith,
        ),
        if (conflicts != null && copyOf != null)
          CopyOfNotice(
            originalTitle: original == null ? null : conflicts.titleOf(original),
            onCompare: conflicts.canCompare(path)
                ? () => unawaited(conflicts.compareWithOriginal(path))
                : null,
          ),
      ],
    );
  }

  void _copyDealtWith() => _saver.copy.value = null;

  // Opens the copy, with what was typed last: a deleted page's text is saved there.
  Future<void> _openCopy(String copy) async {
    await _saver.flush();
    if (!mounted) return;
    _copyDealtWith();
    widget.onOpenPage?.call(copy, widget.conflicts?.titleOf(copy) ?? 'Untitled', OpenIn.here);
  }

  // Compare with original… opened this page to compare it with a copy.
  void _compareAsked() {
    final asked = widget.conflicts?.asked.value;
    if (!mounted || asked == null || asked.page != widget.doc.path) return;
    widget.conflicts!.asked.value = null;
    unawaited(_compare(asked.copy));
  }

  // The Compare sheet for this page and its copy `copy`; what was typed is saved first.
  Future<void> _compare(String copy) async {
    await _saver.flush();
    if (!mounted) return;
    final backend = widget.backend;
    final path = widget.doc.path;
    // The copy as compared, so a keep is refused if it changed since.
    var copyRev = '';
    await showConflictCompare(
      context,
      title: _title.value,
      notices: widget.notices,
      name: signedInName(backend),
      compare: () async {
        copyRev = (await backend.readPage(copy)).note.rev;
        return backend.compareNotes(path, copy);
      },
      keep: (side) async {
        // A window resized meanwhile shows the page in a new editor.
        final saver = widget.pages.unsaved.saverOf(path) ?? _saver;
        await saver.exclusive((rev) async {
          if (side == KeptSide.mine) return backend.keepCopy(path, rev, copy, copyRev);
          await backend.keepTheirs(path, rev, copy, copyRev);
          return backend.readPage(path);
        });
        if (saver.copy.value?.path == copy) saver.copy.value = null;
        await widget.conflicts?.binned(copy);
        widget.notices?.say(
          side == KeptSide.mine ? 'Kept your version.' : 'Kept the page as it was.',
        );
      },
    );
  }

  // The task line the Tasks view opened this page at: the selection goes to its end and it
  // scrolls into view, without taking the focus (and a phone's keyboard).
  void _revealAsked() {
    final asked = widget.pages.reveal.value;
    if (!mounted || asked == null || asked.path != widget.doc.path) return;
    widget.pages.reveal.value = null;
    final doc = _editor.document;
    final at = taskLineAt(doc, asked.words);
    if (at < 0) return;
    final line = doc[at];
    _editor.setSelection(DocSelection.collapsed(DocPosition(line.id, line.length)), focus: false);
    _editor.reveal(line.id);
  }

  // Enter in the title goes to the start of the page's first line.
  void _toFirstLine() {
    final doc = _editor.document;
    final first = doc.textLineFrom(0, 1);
    if (first >= 0) _editor.moveCaret(DocPosition(doc[first].id, 0));
  }

  @override
  void didUpdateWidget(PageBody old) {
    super.didUpdateWidget(old);
    if (identical(widget.doc, old.doc)) return;
    // Text the page's editor before this one left behind, as its save failed.
    final kept = _saver.untouched ? widget.pages.unsaved.take(widget.doc.path) : null;
    // A title typed and not saved yet stays.
    if (kept != null || !_saver.hasUnsaved) {
      _title.value = kept?.title ?? widget.doc.title ?? widget.listedTitle;
    }
    kept == null ? _saver.adoptExternal(widget.doc) : _saver.resume(kept);
  }

  @override
  void dispose() {
    // Before the editor goes, as its text is taken from it.
    widget.pages.unsaved.closes(_saver);
    final schema = _schema;
    if (schema != null) {
      widget.pages.hidesSchema(widget.doc.path, schema);
      _schemaChanges?.cancel();
      schema.dispose();
    }
    widget.pages.reveal.removeListener(_revealAsked);
    widget.conflicts?.asked.removeListener(_compareAsked);
    _webImages.dispose();
    _editor.dispose();
    _review.dispose();
    _files?.dispose();
    _links.dispose();
    _subPages.dispose();
    _hands.dispose();
    _title.dispose();
    _hovered.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => _view;
}

// The first line of the first to-do item holding all of `words` (the Tasks view's text, its
// dates and priority left out) in order; -1 when none does.
@visibleForTesting
int taskLineAt(EditorDocument doc, String words) {
  final wanted = words.split(RegExp(r'\s+')).where((word) => word.isNotEmpty).toList();
  for (var at = 0; at < doc.length; at++) {
    final line = doc[at];
    final depth = line.itemDepth;
    if (!line.isText || depth < 0 || line.path[depth].type != 'taskItem') continue;
    if (!startsFrame(doc, at, depth)) continue;
    final have = line.inline.runs.map((run) => run.words).join().split(RegExp(r'\s+'));
    var next = 0;
    for (final word in have) {
      if (next < wanted.length && word == wanted[next]) next++;
    }
    if (next == wanted.length) return at;
  }
  return -1;
}
