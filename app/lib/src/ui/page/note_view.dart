// An open page: its title, then its body in the block editor (lib/src/editor), saved as
// it is edited, then the pages linking to it and naming it.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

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
import '../../editor/widgets/inline_look.dart';
import '../../rust/api/page.dart';
import '../../rust/api/review.dart';
import '../../state/conflicts.dart';
import '../../state/notices.dart';
import '../../state/page_links.dart';
import '../../state/page_store.dart';
import '../../state/tabs_state.dart';
import '../keys.dart';
import '../layout.dart';
import '../pressable.dart';
import '../title_morph.dart';
import '../tokens.dart';
import 'conflict_compare.dart';
import 'conflict_notices.dart';
import 'page_art.dart';
import 'page_links_footer.dart';
import 'property_bar.dart';

class NoteView extends StatelessWidget {
  const NoteView({
    super.key,
    required this.path,
    required this.title,
    required this.pages,
    required this.backend,
    this.spelling,
    this.onOpenPage,
    this.notices,
    this.vaultChanges,
    this.around,
    this.readOnly = false,
    this.conflicts,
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
          notices: notices,
          vaultChanges: vaultChanges,
          around: around,
          readOnly: readOnly,
          conflicts: conflicts,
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

// The room above and below a page's column: the page tools' bar over the top, and a place to
// click under the last line.
const pageTopRoom = Space.xxl + Space.xl;
const pageBottomRoom = 120.0;

class _NoteColumn extends StatelessWidget {
  const _NoteColumn({required this.itemCount, required this.itemBuilder});

  final int itemCount;
  final IndexedWidgetBuilder itemBuilder;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final side = ((constraints.maxWidth - NoteWidth.of(context)) / 2).clamp(
          viewSide(context),
          double.infinity,
        );
        return ListView.builder(
          padding: EdgeInsets.fromLTRB(side, pageTopRoom, side, pageBottomRoom),
          itemCount: itemCount,
          itemBuilder: itemBuilder,
        );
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
    this.notices,
    this.vaultChanges,
    this.around,
    this.readOnly = false,
    this.conflicts,
  });

  final PageDoc doc;
  final String listedTitle;
  final Backend backend;
  final PageStore pages;
  final SpellSource? spelling;
  final void Function(String path, String title, OpenIn where)? onOpenPage;
  final Notices? notices;
  final Stream<List<String>>? vaultChanges;
  final PagesAround? around;
  final bool readOnly;
  final Conflicts? conflicts;

  @override
  State<PageBody> createState() => _PageBodyState();
}

class _PageBodyState extends State<PageBody> {
  late final EditorController _editor;
  late final NoteSaver _saver;
  late final PageReview _review;
  late final FileImport? _files;
  late final ValueNotifier<String> _title;
  late final PageLinks _links;
  late final Widget _view;
  final _hovered = ValueNotifier(false);
  late final OpenEdits _edits = (flush: _saver.flush, unsaved: _unsaved);

  bool _unsaved() => _saver.hasUnsaved;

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
    _review = PageReview(
      backend: backend,
      path: doc.path,
      rights: rights,
      review: _saver.review,
      write: _saver.exclusive,
    );
    final editable = _editor.editable;
    final files = editable
        ? FileImport(backend: backend, path: doc.path, editor: _editor, write: _saver.exclusive)
        : null;
    _files = files;
    _editor
      ..onEdited = _saver.schedule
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
    _title = ValueNotifier(doc.title ?? widget.listedTitle);
    widget.pages.editing(doc.path, _edits);
    widget.pages.showsSaver(doc.path, _saver);
    _links = PageLinks(
      backend: backend,
      path: doc.path,
      title: _title,
      notices: widget.notices,
      vaultChanges: widget.vaultChanges,
    );
    _view = EditorView(
      editor: _editor,
      files: _files,
      footer: PageLinksFooter(
        links: _links,
        editable: editable,
        onOpenPage: (path, title) => widget.onOpenPage?.call(path, title, clickIntent()),
      ),
      header: _Header(
        path: doc.path,
        title: _title,
        renaming: widget.pages.renaming,
        saving: _saver.state,
        onRetry: _saver.retry,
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
        // Shown as they are where the page can't be edited.
        properties: IgnorePointer(
          ignoring: !editable,
          child: PropertyBar(saver: _saver, editable: editable, asked: widget.pages.propertyAsked),
        ),
        notices: _conflictNotices(editable),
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
          saving: _saver.state,
          onOpenCopy: (copy) =>
              widget.onOpenPage?.call(copy, conflicts?.titleOf(copy) ?? 'Untitled', OpenIn.here),
          onCompare: editable ? _compare : null,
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
      compare: () async {
        copyRev = (await backend.readPage(copy)).note.rev;
        return backend.compareNotes(path, copy);
      },
      keep: (side) async {
        await _saver.exclusive((rev) async {
          if (side == KeptSide.mine) return backend.keepCopy(path, rev, copy, copyRev);
          await backend.keepTheirs(path, rev, copy, copyRev);
          return backend.readPage(path);
        });
        if (_saver.state.value is SaveConflict) _saver.state.value = const SaveIdle();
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
    if (!identical(widget.doc, old.doc)) {
      _title.value = widget.doc.title ?? widget.listedTitle;
      _saver.adoptExternal(widget.doc);
    }
  }

  @override
  void dispose() {
    widget.pages.closed(widget.doc.path, _edits);
    widget.pages.hidesSaver(widget.doc.path, _saver);
    widget.pages.reveal.removeListener(_revealAsked);
    widget.conflicts?.asked.removeListener(_compareAsked);
    _saver.leave();
    _editor.dispose();
    _review.dispose();
    _files?.dispose();
    _links.dispose();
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
    final have = line.text.split(RegExp(r'\s+'));
    var next = 0;
    for (final word in have) {
      if (next < wanted.length && word == wanted[next]) next++;
    }
    if (next == wanted.length) return at;
  }
  return -1;
}

class _Header extends StatelessWidget {
  const _Header({
    required this.path,
    required this.title,
    required this.renaming,
    required this.saving,
    required this.onRetry,
    required this.editable,
    required this.onTitle,
    required this.onEnter,
    required this.hovered,
    required this.art,
    required this.properties,
    required this.notices,
  });

  // The sidebar or palette title morphs into this page's.
  final String path;
  final ValueListenable<String> title;
  final ValueNotifier<String?> renaming;
  final ValueListenable<SaveState> saving;
  final VoidCallback onRetry;
  final bool editable;
  final ValueChanged<String> onTitle;
  final VoidCallback onEnter;
  // Whether the pointer is over the header, which shows the art's quiet buttons.
  final ValueNotifier<bool> hovered;
  // The cover and icon, above the title.
  final Widget art;
  final Widget properties;
  // About conflict copies, under the properties.
  final Widget notices;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      onEnter: (_) => hovered.value = true,
      onExit: (_) => hovered.value = false,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SaveLine(saving: saving, onRetry: onRetry),
          art,
          _TitleField(
            title: title,
            renaming: renaming,
            path: path,
            readOnly: !editable,
            onChanged: onTitle,
            onEnter: onEnter,
          ),
          properties,
          notices,
        ],
      ),
    );
  }
}

// The title, edited in place as the page's `title` property; the sidebar or palette title
// morphs into it. Rename puts the cursor in it with the title selected, so typing replaces it.
class _TitleField extends StatefulWidget {
  const _TitleField({
    required this.title,
    required this.renaming,
    required this.path,
    required this.readOnly,
    required this.onChanged,
    required this.onEnter,
  });

  final ValueListenable<String> title;
  final ValueNotifier<String?> renaming;
  final String path;
  final bool readOnly;
  final ValueChanged<String> onChanged;
  final VoidCallback onEnter;

  @override
  State<_TitleField> createState() => _TitleFieldState();
}

class _TitleFieldState extends State<_TitleField> {
  late final _text = TextEditingController(text: widget.title.value);
  final _focus = FocusNode(debugLabel: 'title');

  @override
  void initState() {
    super.initState();
    widget.title.addListener(_shown);
    widget.renaming.addListener(_rename);
    // Asked for before the page showed.
    WidgetsBinding.instance.addPostFrameCallback((_) => _rename());
  }

  // Another app's change shows unless the title is being typed in.
  void _shown() {
    if (!_focus.hasFocus && _text.text != widget.title.value) _text.text = widget.title.value;
  }

  void _rename() {
    if (!mounted || widget.readOnly || widget.renaming.value != widget.path) return;
    widget.renaming.value = null;
    _focus.requestFocus();
    _text.selection = TextSelection(baseOffset: 0, extentOffset: _text.text.length);
  }

  @override
  void dispose() {
    widget.renaming.removeListener(_rename);
    widget.title.removeListener(_shown);
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final style = TextStyle(
      fontSize: Font.title,
      fontWeight: FontWeight.w600,
      height: 1.2,
      letterSpacing: -0.6,
      color: palette.text,
    );
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.md),
      child: Semantics(
        header: true,
        child: MorphTarget(
          path: widget.path,
          text: _text.text.isEmpty ? 'Untitled' : _text.text,
          style: style,
          child: TextField(
            controller: _text,
            focusNode: _focus,
            readOnly: widget.readOnly,
            style: style,
            maxLines: null,
            cursorColor: palette.text,
            textInputAction: TextInputAction.next,
            onChanged: widget.onChanged,
            onSubmitted: (_) => widget.onEnter(),
            decoration: InputDecoration.collapsed(
              hintText: 'Untitled',
              hintStyle: style.copyWith(color: palette.faint),
            ),
          ),
        ),
      ),
    );
  }
}

// What the last save did, in a quiet line above the title; read out when it goes wrong. A
// failed save offers Retry, which saves at once. Public so tests can count its rebuilds.
class SaveLine extends StatelessWidget {
  const SaveLine({super.key, required this.saving, required this.onRetry});

  final ValueListenable<SaveState> saving;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    // At least a line tall; a failed save's Retry is a finger's size on touch, and the line
    // grows to it.
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 20),
      child: ValueListenableBuilder<SaveState>(
        valueListenable: saving,
        builder: (context, state, _) {
          final (words, problem) = switch (state) {
            SaveIdle() => ('', false),
            SaveRunning() => ('Saving…', false),
            SaveDone(merged: false) => ('Saved', false),
            SaveDone(merged: true) => ('Saved, with changes made elsewhere', false),
            // The notice under the properties says these, with what to do.
            SaveConflict() || SaveDeleted() => ('', false),
            SaveFailed(:final words) => ('Couldn’t save. $words', true),
          };
          final line = Semantics(
            liveRegion: problem,
            child: Text(
              words,
              // Left, clear of the History button at the page's top right.
              textAlign: TextAlign.left,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: Font.small,
                color: problem ? palette.error : palette.faint,
              ),
            ),
          );
          if (state is! SaveFailed) return line;
          return Row(
            children: [
              Flexible(child: line),
              const SizedBox(width: Space.xs),
              Pressable(
                onPressed: onRetry,
                padding: const EdgeInsets.symmetric(horizontal: Space.xs),
                child: Text(
                  'Retry',
                  style: TextStyle(
                    fontSize: Font.small,
                    fontWeight: FontWeight.w500,
                    color: palette.error,
                  ),
                ),
              ),
            ],
          );
        },
      ),
    );
  }
}

// The title of a page still loading.
class _Title extends StatelessWidget {
  const _Title(this.title);

  final String title;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = title.isEmpty ? 'Untitled' : title;
    final style = TextStyle(
      fontSize: Font.title,
      fontWeight: FontWeight.w600,
      height: 1.2,
      letterSpacing: -0.6,
      color: title.isEmpty ? palette.faint : palette.text,
    );
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.xl),
      child: Semantics(header: true, child: Text(shown, style: style)),
    );
  }
}

// The title, then static bars where the text will be (no pulse).
class _PageSkeleton extends StatelessWidget {
  const _PageSkeleton({required this.title});

  final String title;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    const widths = [1.0, 0.92, 0.97, 0.6];
    return Semantics(
      label: 'Loading $title',
      child: _NoteColumn(
        itemCount: widths.length + 1,
        itemBuilder: (context, index) => index == 0
            ? _Title(title)
            : Padding(
                padding: const EdgeInsets.symmetric(vertical: Space.tight),
                child: FractionallySizedBox(
                  alignment: Alignment.centerLeft,
                  widthFactor: widths[index - 1],
                  child: Container(
                    // A line of text's height.
                    height: Font.ui,
                    decoration: BoxDecoration(
                      color: palette.codeFill,
                      borderRadius: BorderRadius.circular(Space.radiusSm),
                    ),
                  ),
                ),
              ),
      ),
    );
  }
}

class _PageFailed extends StatelessWidget {
  const _PageFailed({required this.title, required this.words, required this.onRetry});

  final String title;
  final String words;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return _NoteColumn(
      itemCount: 2,
      itemBuilder: (context, index) => index == 0
          ? _Title(title)
          : Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Couldn’t open this page. $words',
                  style: TextStyle(fontSize: Font.body, color: palette.error),
                ),
                const SizedBox(height: Space.sm),
                Pressable(
                  onPressed: onRetry,
                  child: Text(
                    'Try again',
                    style: TextStyle(fontSize: Font.ui, color: palette.link),
                  ),
                ),
              ],
            ),
    );
  }
}
