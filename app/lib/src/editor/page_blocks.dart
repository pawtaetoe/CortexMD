// Pages the editor makes from its menus and blocks (docs/03 §3), as the React editor does:
// the slash menu's Page, Create in the page-link menu, and the block menu's Turn into page
// and Move to…. Blocks move in one vault commit with their new home, through the page's
// saver, and the page then shows what was written.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../state/kept_per_page.dart';
import '../state/notices.dart';
import '../state/page_paths.dart';
import '../state/tabs_state.dart';
import 'editor_backend.dart';
import 'editor_controller.dart';
import 'review.dart';

// The `[[target]]` naming page `path`: its path in its side's vault, without `.md`.
String linkTarget(String path) => plainPath(path).replaceFirst(RegExp(r'\.md$'), '');

// What the app around a page lends its editor for this.
@immutable
class PagesAround {
  const PagesAround({required this.pick, required this.made, required this.folds});

  // Asks for a page on the side of `page` to move blocks to; null when closed.
  final Future<({String path, String title})?> Function(String page) pick;
  // Pages were made or changed, for the sidebar to read again.
  final VoidCallback made;
  // Each page's folded headings, kept on the device.
  final KeptPerPage<List<String>> folds;
}

class PageBlocks {
  PageBlocks({
    required this.backend,
    required this.path,
    required this.editor,
    required this._write,
    this.around,
    this.notices,
  });

  final EditorBackend backend;
  final String path;
  final EditorController editor;
  final PageWrite _write;
  final PagesAround? around;
  final Notices? notices;

  // The slash menu's Page: an Untitled page inside this one, linked on its own line at line
  // `lineId`, then opened.
  Future<void> newSubPage(int lineId) async {
    final String made;
    try {
      made = await backend.createTitledSubPage(path, '');
    } on Object catch (error) {
      notices?.error('Couldn’t make the page. ${failureWords(error)}');
      return;
    }
    editor.linkOnOwnLine(lineId, made);
    around?.made();
    editor.onOpenPage?.call(made, 'Untitled', OpenIn.here);
  }

  // Create in the page-link menu: a page inside this one titled `title`, then `link`ed.
  Future<void> createLinked(String title, void Function(String path) link) async {
    final String made;
    try {
      made = await backend.createTitledSubPage(path, title);
    } on Object catch (error) {
      notices?.error('Couldn’t make “$title”. ${failureWords(error)}');
      return;
    }
    link(made);
    around?.made();
  }

  // Turn into page: the block at line `lineId` becomes a page inside this one, titled by
  // its first text, and a link to it takes its place.
  Future<void> turnIntoPage(int lineId) =>
      _moveOut(lineId, 'Turned into a page', (title) => backend.subPagePath(path, title));

  // Move to…: the block at line `lineId` goes to the end of a page chosen.
  Future<void> moveTo(int lineId) async {
    final pick = around?.pick;
    final target = pick == null ? null : await pick(path);
    if (target == null) return;
    await _moveOut(lineId, 'Moved to ${target.title}', null, to: target.path);
  }

  // Takes the block out in one commit with its new home: a new sub-page (`newPage` gives
  // its path from its title) or the end of page `to`.
  Future<void> _moveOut(
    int lineId,
    String done,
    Future<String> Function(String title)? newPage, {
    String? to,
  }) async {
    try {
      await _write((rev) async {
        final title = editor.blockTitle(lineId);
        if (title == null) throw StateError('The block was deleted before it could move.');
        final target = newPage == null ? to! : await newPage(title);
        final taken = editor.takeOut(lineId, linkTo: newPage == null ? null : target);
        if (taken == null) throw StateError('The block was deleted before it could move.');
        return backend.moveBlocks(
          path,
          rev,
          body: await backend.pageMarkdown(taken.page),
          blocks: await backend.pageMarkdown(taken.block),
          to: target,
          title: newPage == null ? null : title,
        );
      });
    } on StateError catch (error) {
      notices?.error(error.message);
      return;
    } on Object catch (error) {
      notices?.error('Couldn’t move the block. ${failureWords(error)}');
      return;
    }
    notices?.say(done);
    around?.made();
  }
}
