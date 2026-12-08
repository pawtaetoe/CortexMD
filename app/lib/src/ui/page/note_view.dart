// An open page: its title, then its body in the block editor (lib/src/editor), saved as
// it is edited.
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../editor/editor_controller.dart';
import '../../editor/model/document.dart';
import '../../editor/note_saver.dart';
import '../../editor/widgets/editor_view.dart';
import '../../editor/widgets/inline_look.dart';
import '../../rust/api/page.dart';
import '../../state/page_store.dart';
import '../pressable.dart';
import '../title_morph.dart';
import '../tokens.dart';

class NoteView extends StatelessWidget {
  const NoteView({
    super.key,
    required this.path,
    required this.title,
    required this.pages,
    required this.backend,
  });

  final String path;
  // The title the sidebar or search listed, until the page's own is read.
  final String title;
  final PageStore pages;
  final Backend backend;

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

class _NoteColumn extends StatelessWidget {
  const _NoteColumn({required this.itemCount, required this.itemBuilder});

  final int itemCount;
  final IndexedWidgetBuilder itemBuilder;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final side = ((constraints.maxWidth - Space.noteWidth) / 2).clamp(
          Space.xxl,
          double.infinity,
        );
        return ListView.builder(
          padding: EdgeInsets.fromLTRB(side, 56, side, 120),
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
  });

  final PageDoc doc;
  final String listedTitle;
  final Backend backend;
  final PageStore pages;

  @override
  State<PageBody> createState() => _PageBodyState();
}

class _PageBodyState extends State<PageBody> {
  late final EditorController _editor;
  late final NoteSaver _saver;
  late final ValueNotifier<String> _title;
  late final Widget _view;

  @override
  void initState() {
    super.initState();
    final doc = widget.doc;
    _editor = EditorController(
      document: EditorDocument.fromJson((jsonDecode(doc.docJson) as Map).cast<String, Object?>()),
      codec: widget.backend,
      look: const NoteInlineLook(),
    );
    _saver = NoteSaver(
      path: doc.path,
      page: doc,
      backend: widget.backend,
      editor: _editor,
      onSaved: widget.pages.saved,
    );
    _editor.onEdited = _saver.schedule;
    _title = ValueNotifier(doc.title ?? widget.listedTitle);
    _view = EditorView(
      editor: _editor,
      header: _Header(path: doc.path, title: _title, saving: _saver.state),
    );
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
    _saver.leave();
    _editor.dispose();
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => _view;
}

class _Header extends StatelessWidget {
  const _Header({required this.path, required this.title, required this.saving});

  // The sidebar or palette title morphs into this page's.
  final String path;
  final ValueListenable<String> title;
  final ValueListenable<SaveState> saving;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _SaveLine(saving: saving),
        ValueListenableBuilder<String>(
          valueListenable: title,
          builder: (context, title, _) => _Title(title, path: path),
        ),
      ],
    );
  }
}

// What the last save did, in a quiet line above the title; read out when it goes wrong.
class _SaveLine extends StatelessWidget {
  const _SaveLine({required this.saving});

  final ValueListenable<SaveState> saving;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return SizedBox(
      height: 20,
      child: ValueListenableBuilder<SaveState>(
        valueListenable: saving,
        builder: (context, state, _) {
          final (words, problem) = switch (state) {
            SaveIdle() => ('', false),
            SaveRunning() => ('Saving…', false),
            SaveDone(merged: false) => ('Saved', false),
            SaveDone(merged: true) => ('Saved, with changes made elsewhere', false),
            SaveConflict(:final copy) => (
              'This page changed elsewhere at the same time. Your edits are in “$copy”.',
              true,
            ),
            SaveDeleted(:final copy) => (
              'This page was deleted elsewhere. Your edits are in “$copy”.',
              true,
            ),
            SaveFailed(:final words) => ('Couldn’t save. $words', true),
          };
          return Semantics(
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
        },
      ),
    );
  }
}

// The title; on an opened page (`path` given) the sidebar or palette title morphs into it.
class _Title extends StatelessWidget {
  const _Title(this.title, {this.path});

  final String title;
  final String? path;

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
    final text = Text(shown, style: style);
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.xl),
      child: Semantics(
        header: true,
        child: path == null
            ? text
            : MorphTarget(path: path!, text: shown, style: style, child: text),
      ),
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
                padding: const EdgeInsets.symmetric(vertical: 7),
                child: FractionallySizedBox(
                  alignment: Alignment.centerLeft,
                  widthFactor: widths[index - 1],
                  child: Container(
                    height: 14,
                    decoration: BoxDecoration(
                      color: palette.codeFill,
                      borderRadius: BorderRadius.circular(4),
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
