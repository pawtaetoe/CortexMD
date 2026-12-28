part of 'workspace.dart';

// Opening, making, moving and binning pages, and importing from Notion.
mixin _WorkspacePages on _WorkspaceCore {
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

  // Opens a task's page with the caret on its line, here or in a new tab.
  Future<void> openTask(TaskItem task, [OpenIn where = OpenIn.here]) {
    pages.reveal.value = (path: task.path, words: task.text);
    // `openPageIn` is an extension on `Workspace`, which this mixin is only part of.
    return (this as Workspace).openPageIn(task.path, task.title, where);
  }

  // Opens the page in the active tab once it is read, so the last view stays until the
  // next is ready (docs/03 §4); a newer open wins. Its section unfolds. False when a newer
  // open won and this one showed nothing.
  @override
  Future<bool> openPage(String path, String title) async {
    final opening = ++_opening;
    sidebar.reveal(path);
    await pages.load(path);
    if (opening != _opening) return false;
    phoneNav.beforePageOpens();
    tabs.show(PageTarget(path, title));
    recents.opened(path, title);
    return true;
  }

  // Opens the page with the cursor in its title, selected, so typing renames it; not when a
  // newer open won, or the title would be selected whenever the page opens later.
  Future<void> openToName(String path, String title) async {
    if (await openPage(path, title)) pages.rename(path);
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

  // The Bin of `side`; else of the side a page last went there from, while that side has a Bin
  // to show, else of the side New page uses.
  void openBin([String? side]) {
    final last = lastBinnedSide;
    final section = last == null ? null : sidebar.section(last);
    final shows = section != null && section.writable && section.kind != SideKind.shared;
    tabs.openView(BinTarget(side ?? (shows ? section.id : defaultSide)));
  }

  // A new Untitled page on `side`, opened with the cursor in its title.
  Future<void> newPage([String? side]) async {
    try {
      final path = await backend.createPage(side ?? defaultSide);
      await refreshTrees();
      await openToName(path, 'Untitled');
    } on Object catch (error) {
      notices.error('Couldn’t make a page. ${failureWords(error)}');
    }
  }

  // The templates, by title: pages under the root `templates/` folder in any case, on either
  // side (React's isTemplate).
  List<(String, String)> get templates => [
    for (final MapEntry(key: path, value: title) in sidebar.pageTitles.entries)
      if (isTemplate(path)) (path, title),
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
  // puts them; its pictures go in after the text, then the page opens. True once the text is in,
  // even when a picture isn't, as saving again would put it in twice.
  Future<bool> takeShare(IncomingShare share, {String? page, required String title}) async {
    final SharedPage shared;
    try {
      for (final image in share.images) {
        if (await image.size() > maxAttachmentBytes) {
          throw StateError(
            '“${_pictureName(image)}” is larger than 100 MB, the most a file can be.',
          );
        }
      }
      shared = await backend.shareInto(
        page: page,
        side: defaultSide,
        title: title,
        text: share.text,
        subject: share.subject,
      );
    } on StateError catch (error) {
      notices.error('Couldn’t save what was shared. ${error.message}');
      return false;
    } on Object catch (error) {
      notices.error('Couldn’t save what was shared. ${failureWords(error)}');
      return false;
    }
    final missing = await _addPictures(shared, share.images);
    await refreshTrees();
    final name = sidebar.titleOf(shared.path) ?? title;
    await openPage(shared.path, name);
    if (missing.isEmpty) {
      notices.say('Saved to “$name”.');
      return true;
    }
    // A share of pictures only has no text to call saved.
    final hasText = share.text.trim().isNotEmpty;
    notices.error(
      [
        if (hasText) 'Saved the text to “$name”.',
        for (final MapEntry(key: reason, value: names) in missing.entries)
          'Couldn’t add ${_names(names)}${hasText ? '' : ' to “$name”'}: $reason',
      ].join(' '),
    );
    return true;
  }

  // Puts the pictures into the page, past any that fail; those by why they failed.
  Future<Map<String, List<String>>> _addPictures(
    SharedPage shared,
    List<IncomingFile> images,
  ) async {
    final missing = <String, List<String>>{};
    var rev = shared.rev;
    for (final image in images) {
      try {
        final imported = await backend.importFile(
          shared.path,
          rev,
          name: image.name,
          bytes: await image.read(),
        );
        rev = imported.page.note.rev;
      } on Object catch (error) {
        missing.putIfAbsent(failureWords(error), () => []).add(_pictureName(image));
      }
    }
    return missing;
  }

  static String _pictureName(IncomingFile image) => image.name ?? 'the picture';

  // Moves `page` inside `parent`, or to the top level of `side`; says what it did with Undo
  // (docs/03 §4, Moving Across).
  Future<void> movePage(String page, {String? parent, String? side}) async {
    if (!canMoveTo(page, parent, side)) return;
    final title = pageName(page);
    final where = parent != null
        ? 'inside ${pageName(parent)}'
        : side != null && side != sideOf(page)
        ? 'to ${_sideName(side)}'
        : 'to the top level';
    if (!await savedFirst(page)) return;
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
    return ask == null || await ask('Move ${pageName(page)}?', words, 'Move');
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
    sidebar.followMoves(moves);
  }

  // A move within a side moves back; one across sides brings the source back from its
  // side's Bin as it was, and bins the copy with what was typed since.
  Future<void> _undoMove(String from, String now) async {
    if (!await savedFirst(now)) return;
    final side = sideOf(from);
    var left = '';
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
        left = ' Anything changed since the move is in the ${_sideName(sideOf(now))} Bin.';
      }
      notices.say('Moved ${pageName(from)} back.$left');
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
      notices.say('Deleted ${item.title} forever.');
      return true;
    } on Object catch (error) {
      notices.error('Couldn’t delete ${item.title}. ${failureWords(error)}');
      return false;
    }
  }

  // Writes a past version back as a new one, so the current text, saved first, stays in history.
  Future<bool> restoreVersion(String path, PageVersion version, String when) async {
    if (!await savedFirst(path)) return false;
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
}

String _names(List<String> people) => switch (people) {
  [final one] => one,
  [final one, final two] => '$one and $two',
  _ => '${people.take(people.length - 1).join(', ')} and ${people.last}',
};

// Who a page in the Bin is gone for, besides the user; null when only they had it.
String? binWords(AccessImpact impact) {
  final losing = impact.losing;
  final who = [
    if (losing.length > 3) ...[...losing.take(2), '${losing.length - 2} others'] else ...losing,
    if (impact.links > 0) '${losing.isEmpty ? 'Anyone' : 'anyone'} with its public link',
  ];
  return who.isEmpty ? null : '${_names(who)} can no longer open it.';
}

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
