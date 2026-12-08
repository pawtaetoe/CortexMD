// An open page, read-only: its title, then its blocks in a lazy list at the note's width.
import 'package:flutter/material.dart';

import '../../rust/api/page.dart';
import '../../state/page_store.dart';
import '../pressable.dart';
import '../title_morph.dart';
import '../tokens.dart';
import 'block_view.dart';

class NoteView extends StatelessWidget {
  const NoteView({super.key, required this.path, required this.title, required this.pages});

  final String path;
  // The title the sidebar or search listed, until the page's own is read.
  final String title;
  final PageStore pages;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<PageState>(
      valueListenable: pages.watch(path),
      builder: (context, state, _) => switch (state) {
        PageLoaded(:final doc) => PageBody(doc: doc, listedTitle: title),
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

// The page's text; public so render-scope tests can count its rebuilds.
class PageBody extends StatelessWidget {
  const PageBody({super.key, required this.doc, required this.listedTitle});

  final PageDoc doc;
  final String listedTitle;

  @override
  Widget build(BuildContext context) {
    final blocks = doc.blocks;
    return SelectionArea(
      child: _NoteColumn(
        itemCount: blocks.length + 1,
        itemBuilder: (context, index) => index == 0
            ? _Title(doc.title ?? listedTitle, path: doc.path)
            : BlockView(
                block: blocks[index - 1],
                previous: index > 1 ? blocks[index - 2] : null,
                next: index < blocks.length ? blocks[index] : null,
              ),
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
