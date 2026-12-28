// What a page's ⋯ menu does (docs/03 §4, Page Header; the React app's PageMenu): open it in
// a new tab, copy its path or its Markdown, ask an agent to review it, duplicate it, rename
// it, add a sub-page, show its history, and move it to the Bin with Undo. Each saves what was
// typed in the page first, so the files it reads or moves hold it.
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../core/backend.dart';
import '../rust/api/views.dart';
import 'agent_review.dart';
import 'page_paths.dart';
import 'tabs_state.dart';
import 'workspace.dart';

extension PageActions on Workspace {
  // Opens the page in a new tab after the current one, and shows it.
  Future<void> openInNewTab(String path, String title) async {
    await pages.load(path);
    tabs.open(PageTarget(path, title));
    recents.opened(path, title);
  }

  // Opens the page where a click asked (docs/03 §4 item 10): here, or in a new tab behind
  // or in front of this one.
  Future<void> openPageIn(String path, String title, OpenIn where) async {
    switch (where) {
      case OpenIn.here:
        await openPage(path, title);
      case OpenIn.front:
        await openInNewTab(path, title);
      case OpenIn.behind:
        // The tab shows at once; its page is read meanwhile, so it is ready when chosen.
        tabs.open(PageTarget(path, title), behind: true);
        await pages.load(path);
    }
  }

  // The page's path inside its side's vault, as links and files name it.
  Future<void> copyPath(String path) async {
    await Clipboard.setData(ClipboardData(text: plainPath(path)));
    notices.say('Copied the file path.');
  }

  // Sets how far agents may change the open page (its `write_policy`); says so when app-core
  // refuses.
  void setAgentAccess(String path, String level) {
    try {
      pages.setProperty(path, 'write_policy', level);
    } on Object catch (error) {
      notices.error('Couldn’t change agent access for ${pageName(path)}. ${failureWords(error)}');
    }
  }

  // Whether an agent's review can be asked for the page: it is open in an editor, which
  // holds its properties, and can change.
  bool canRequestReview(String path) => writable(path) && pages.propertiesOf(path) != null;

  // Asks the user's agent to review the open page: sets its `review_mode` if it differs, saved
  // before the prompt goes out so the file holds it, and copies the prompt.
  Future<void> requestAgentReview(String path, ReviewMode mode) async {
    try {
      if (pages.propertiesOf(path)?['review_mode'] != mode.value) {
        pages.setProperty(path, 'review_mode', mode.value);
      }
    } on Object catch (error) {
      notices.error('Couldn’t ask for a review of ${pageName(path)}. ${failureWords(error)}');
      return;
    }
    if (!await savedFirst(path)) return;
    final prompt = reviewPrompt(
      path: path,
      title: sidebar.titleOf(path) ?? 'Untitled',
      mode: mode,
      serverShown: serverShown,
    );
    await Clipboard.setData(ClipboardData(text: prompt));
    notices.say('Copied the review prompt for your agent.');
  }

  // The page's file, selected in the system's file manager; saved first, so the file holds
  // what was typed.
  Future<void> showInFileManager(String path) async {
    if (!await savedFirst(path)) return;
    try {
      await backend.revealPage(path);
    } on Object catch (error) {
      notices.error('Couldn’t show ${pageName(path)} in the file manager. ${failureWords(error)}');
    }
  }

  // The page's body as Markdown, as saved.
  Future<void> copyContents(String path) async {
    if (!await savedFirst(path)) return;
    try {
      final page = await backend.readPage(path);
      await Clipboard.setData(ClipboardData(text: page.note.body));
      notices.say('Copied the page.');
    } on Object catch (error) {
      notices.error('Couldn’t copy ${pageName(path)}. ${failureWords(error)}');
    }
  }

  // A copy of the page and its sub-pages beside it, opened with its title selected.
  Future<void> duplicatePage(String path) async {
    final title = pageName(path);
    if (!await savedFirst(path)) return;
    try {
      final copy = await backend.duplicatePage(path);
      await refreshTrees();
      notices.say('Duplicated $title.');
      await openToName(copy, sidebar.titleOf(copy) ?? '$title (copy)');
    } on Object catch (error) {
      notices.error('Couldn’t duplicate $title. ${failureWords(error)}');
    }
  }

  // Whether a page that can be changed may be kept as a template: not a shared page, which
  // can't have a Templates page beside it, and not one already.
  bool canSaveAsTemplate(String path) => !sideOf(path).startsWith('shared:') && !isTemplate(path);

  // A copy of the page and its sub-pages kept as templates, under a top-level “Templates” page
  // on its side, made when there is none. The copy keeps the page's title.
  Future<void> saveAsTemplate(String path) async {
    final title = pageName(path);
    if (!await savedFirst(path)) return;
    try {
      final side = sideOf(path);
      final home = sidebar.pageTitles.keys
          .where((each) => sideOf(each) == side && plainPath(each).toLowerCase() == 'templates.md')
          .firstOrNull;
      final folder =
          home ??
          await backend.createNamedPage(side == 'local' ? 'templates.md' : '$side:templates.md');
      final copy = await backend.duplicatePage(path);
      final moved = await backend.movePage(copy, parent: folder);
      await backend.editProperties(movedPath(copy, moved.moves), [
        PropertyEdit(key: 'title', valueJson: jsonEncode(title)),
      ]);
      await refreshTrees();
      notices.say('Saved $title as a template. Find it under New page.');
    } on Object catch (error) {
      notices.error('Couldn’t save $title as a template. ${failureWords(error)}');
    }
  }

  // Opens the page with the cursor in its title, selected, so typing renames it.
  Future<void> renamePage(String path) async {
    if (tabs.currentPath.value == path) return pages.rename(path);
    await openToName(path, pageName(path));
  }

  // A new Untitled page inside `parent`, which unfolds; opened to be named. It starts with
  // `properties` (a board column's status).
  Future<void> newSubPage(String parent, {Map<String, Object?> properties = const {}}) async {
    try {
      final path = await backend.createSubPage(parent);
      if (properties.isNotEmpty) {
        try {
          await backend.editProperties(path, [
            for (final MapEntry(:key, :value) in properties.entries)
              PropertyEdit(key: key, valueJson: jsonEncode(value)),
          ]);
        } on Object catch (error) {
          notices.error('Made the page, but couldn’t set its properties. ${failureWords(error)}');
        }
      }
      sidebar.unfold(parent);
      await refreshTrees();
      await openToName(path, 'Untitled');
    } on Object catch (error) {
      notices.error('Couldn’t make a page inside ${pageName(parent)}. ${failureWords(error)}');
    }
  }

  // The page's history beside it, opened first if another shows.
  Future<void> showHistory(String path) async {
    if (tabs.currentPath.value != path) await openPage(path, pageName(path));
    history.value = path;
  }

  // Moves the page and its sub-pages to their side's Bin: their tabs close, and the notice
  // offers Undo, which puts them back.
  Future<void> binPage(String path) async {
    final title = pageName(path);
    if (!await savedFirst(path)) return;
    // Asked first, as the server can't tell once the page is gone.
    final losing = _binLoses(path);
    try {
      await backend.binPage(path);
    } on Object catch (error) {
      notices.error('Couldn’t move $title to the Bin. ${failureWords(error)}');
      return;
    }
    lastBinnedSide = sideOf(path);
    final shown = history.value;
    if (shown != null && isWithin(shown, path)) history.value = null;
    tabs.closeWithin(path);
    recents.forget(path);
    final putBack = [
      views.forget(path),
      openViews.forget(path),
      pageFonts.forget(path),
      headingFolds.forget(path),
      pins.forget(path),
      sidebar.forget(path),
    ];
    await refreshTrees();
    notices.say(
      ['Moved $title to the Bin.', ?await losing].join(' '),
      actionLabel: 'Undo',
      action: () => _unbin(path, title, putBack),
    );
  }

  // Who else loses the page at `path` in the Bin; null for no one, or when the server can't
  // say in time.
  Future<String?> _binLoses(String path) async {
    final side = sideOf(path);
    if (side.startsWith('shared:')) return 'Everyone it is shared with can no longer open it.';
    if (side.startsWith('space:')) {
      final space = spaceOf(side);
      return space == null || space.members < 2
          ? null
          : 'The other members of ${space.name} can no longer open it.';
    }
    if (side != 'server') return null;
    try {
      final impact = await backend.shareImpact(path, 'local').timeout(const Duration(seconds: 2));
      return binWords(impact);
    } on Object catch (error) {
      debugPrint('Couldn’t read who loses the page: ${failureWords(error)}');
      return null;
    }
  }

  // Restores the page and the choices the device kept for it.
  Future<void> _unbin(String path, String title, List<PutBack> putBack) async {
    final side = sideOf(path);
    try {
      final item = (await backend.bin(side)).where((each) => each.path == path).firstOrNull;
      if (item == null) {
        notices.error('Couldn’t put $title back: it isn’t in the Bin any more.');
        return;
      }
      final back = await backend.restoreBinned(side, item.id);
      for (final each in putBack) {
        each(back);
      }
      await refreshTrees();
      notices.say('Put $title back.', actionLabel: 'Open', action: () => openPage(back, title));
    } on Object catch (error) {
      notices.error('Couldn’t put $title back. ${failureWords(error)}');
    }
  }
}
