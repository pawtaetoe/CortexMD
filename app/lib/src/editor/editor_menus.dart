// The panel and menus floating over the page: the slash menu and the page-link menu, and
// what their entries put in.
part of 'editor_controller.dart';

extension EditorMenus on EditorController {
  // ---- Floating menus ----

  void openPanel(EditorPanel next) {
    if (!editable) return;
    closeMenu();
    panel.value = next;
  }

  // Closes the panel open and gives the caret its focus back.
  void closePanel() {
    if (panel.value == null) return;
    panel.value = null;
    final at = _selection?.extent;
    if (at != null) _focus(at.line);
  }

  void closeMenu() => inlineMenu.value = null;

  // Opens the slash menu at the caret as typing `/` there does, a space first mid-word: the
  // phone keyboard bar's `+`. False where no menu can open (code, a selection, read-only).
  bool openSlashMenu() {
    final selection = _selection;
    if (!editable || selection == null || !selection.isCollapsed) return false;
    final at = selection.extent;
    final line = _doc.byId(at.line);
    if (line == null || line.kind == LineKind.code || line.kind == LineKind.atom) return false;
    final spaced = at.offset == 0 || line.text.codeUnitAt(at.offset - 1) == 0x20;
    if (!insertText(spaced ? '/' : ' /')) return false;
    inlineMenu.value = InlineMenu(
      kind: MenuKind.slash,
      lineId: at.line,
      start: at.offset + (spaced ? 0 : 1),
      trigger: '/',
      left: _slashLeft(at.line),
    );
    return true;
  }

  // The slash items line `lineId` doesn't offer: Due date off a to-do's own line, Page and
  // File where the page makes none.
  Set<SlashAction> _slashLeft(int lineId) {
    final index = _doc.indexOf(lineId);
    final line = _doc[index];
    final depth = line.itemDepth;
    final onTask =
        depth >= 1 && line.path[depth - 1].type == 'taskList' && startsFrame(_doc, index, depth);
    return {
      if (!onTask) SlashAction.dueDate,
      if (pages == null) SlashAction.page,
      if (chooseFiles == null) SlashAction.file,
    };
  }

  // After typing `inserted` at `prefix` in line `lineId`: a `/` at a line's start or after
  // a space opens the slash menu, `[[` or `@` the page-link menu; an open menu follows
  // what is typed after its trigger.
  void _trackMenu(int lineId, int prefix, String inserted) {
    final line = _doc.byId(lineId);
    if (line == null) return;
    final text = line.text;
    if (inlineMenu.value != null) {
      _menuFollowsCaret();
      return;
    }
    // The line may hold less than was typed (stray atom characters dropped).
    if (line.kind == LineKind.code || inserted.length != 1 || prefix >= text.length) return;
    final spaced = prefix == 0 || text.codeUnitAt(prefix - 1) == 0x20;
    InlineMenu open(MenuKind kind, int start, String trigger) => InlineMenu(
      kind: kind,
      lineId: lineId,
      start: start,
      trigger: trigger,
      left: kind == MenuKind.slash ? _slashLeft(lineId) : const {},
    );
    final menu = switch (inserted) {
      '/' when spaced => open(MenuKind.slash, prefix, '/'),
      '@' when spaced => open(MenuKind.link, prefix, '@'),
      '[' when prefix > 1 && text.substring(prefix - 2, prefix) == '![' => open(
        MenuKind.link,
        prefix - 2,
        embedTrigger,
      ),
      '[' when prefix > 0 && text.codeUnitAt(prefix - 1) == 0x5B => open(
        MenuKind.link,
        prefix - 1,
        '[[',
      ),
      _ => null,
    };
    if (menu == null) return;
    inlineMenu.value = menu;
    if (menu.kind == MenuKind.link) _searchLinks(menu);
  }

  // The open menu takes the text from its trigger to the caret as its query, and closes
  // when the caret leaves it or the trigger is gone.
  void _menuFollowsCaret() {
    final menu = inlineMenu.value;
    if (menu == null) return;
    final selection = _selection;
    final line = _doc.byId(menu.lineId);
    final open = menu.start + menu.trigger.length;
    if (line == null ||
        selection == null ||
        !selection.isCollapsed ||
        selection.extent.line != menu.lineId ||
        selection.extent.offset < open ||
        line.text.length < open ||
        line.text.substring(menu.start, open) != menu.trigger) {
      closeMenu();
      return;
    }
    final query = line.text.substring(open, selection.extent.offset);
    if (query.contains('\n') || query.length > 48 || query.startsWith(' ')) {
      closeMenu();
      return;
    }
    if (query == menu.query) return;
    final links = menu.kind == MenuKind.link;
    final next = menu.copyWith(query: query, index: 0, search: links ? MenuSearch.waiting : null);
    inlineMenu.value = next;
    if (links) _searchLinks(next);
  }

  Future<void> _searchLinks(InlineMenu menu) async {
    final query = menu.query.trim();
    List<SearchHit>? hits;
    try {
      hits = query.isEmpty ? const [] : await backend.search(query);
    } on Object {
      hits = null;
    }
    if (_disposed) return;
    final now = inlineMenu.value;
    if (now == null || now.lineId != menu.lineId || now.query != menu.query) return;
    if (hits == null) {
      inlineMenu.value = now.copyWith(
        hits: const [],
        creates: false,
        index: 0,
        search: MenuSearch.failed,
      );
      return;
    }
    final shown = [
      for (final hit in hits)
        if (hit.path != pagePath) hit,
    ].take(8).toList();
    // Create, for a title no page found has; not for an embed.
    final named = shown.any((hit) => hit.title.toLowerCase() == query.toLowerCase());
    inlineMenu.value = now.answeredWith(
      shown,
      creates: pages != null && !now.embeds && query.isNotEmpty && !named,
    );
    // Not into text an input method has begun since.
    final composing = _handles[now.lineId]?.controller?.composing ?? false;
    if (now.search == MenuSearch.queued && !composing) runMenu();
  }

  // Arrow keys in an open menu.
  void moveMenu(int step) {
    final menu = inlineMenu.value;
    if (menu == null || menu.count == 0) return;
    final from = menu.index < 0 && step < 0 ? 0 : menu.index;
    inlineMenu.value = menu.copyWith(index: (from + step) % menu.count);
  }

  void highlightMenu(int index) {
    final menu = inlineMenu.value;
    if (menu != null && index != menu.index) inlineMenu.value = menu.copyWith(index: index);
  }

  // Enter in an open menu, or a press on entry `index`: runs it; false when there is none.
  // While a search is out, Enter and Create wait for its answer, as in the command palette;
  // a page pressed is linked at once.
  bool runMenu([int? index]) {
    final menu = inlineMenu.value;
    if (menu == null) return false;
    final at = index ?? menu.index;
    if (menu.searching && (index == null || at >= menu.hits.length)) {
      inlineMenu.value = menu.copyWith(index: at, search: MenuSearch.queued);
      return true;
    }
    if (at < 0) return true;
    if (at >= menu.count) return false;
    closeMenu();
    return switch (menu.kind) {
      MenuKind.slash => _runSlash(menu, menu.items[at]),
      MenuKind.link when at < menu.hits.length => _linkPage(menu, menu.hits[at].path),
      MenuKind.link => _createLinked(menu),
    };
  }

  // Create in a page-link menu: a sub-page titled as typed, linked where it was typed.
  bool _createLinked(InlineMenu menu) {
    final pages = this.pages;
    if (pages == null) return false;
    unawaited(pages.createLinked(menu.query.trim(), (path) => linkAt(menu, path)));
    return true;
  }

  // The trigger and query of `menu` made a link to page `path`, once it is made; nothing
  // when the line changed meanwhile.
  void linkAt(InlineMenu menu, String path) {
    final line = _doc.byId(menu.lineId);
    final typed = menu.trigger + menu.query;
    if (line == null || line.text.length < menu.end) return;
    if (line.text.substring(menu.start, menu.end) != typed) return;
    _linkPage(menu, path);
  }

  // A link to page `path` on its own line at line `lineId`: that line when it is empty,
  // else a new one after it (the slash menu's Page).
  void linkOnOwnLine(int lineId, String path) {
    final index = _doc.indexOf(lineId);
    if (index < 0 || !editable) return;
    final line = _doc[index];
    final edit = Edit(_doc);
    var at = line.id;
    if (line.isText && line.text.isEmpty) {
      edit.set(index, line.copyWith(inline: _linkTo(path)));
    } else {
      final added = _doc.newLine(LineKind.paragraph, line.path, inline: _linkTo(path));
      edit.splice(index + 1, 0, [added]);
      at = added.id;
    }
    _commit(edit, EditKind.other, _here, DocSelection.collapsed(DocPosition(at, 1)), focus: false);
  }

  // The trigger and query typed are taken out, then the item's block goes in.
  bool _runSlash(InlineMenu menu, SlashItem item) {
    final index = _doc.indexOf(menu.lineId);
    if (index < 0) return false;
    final before = _here;
    final edit = Edit(_doc);
    final line = _doc[index];
    replaceText(edit, index, menu.start, menu.end.clamp(menu.start, line.length), '', const []);
    var focus = true;
    DocPosition caret = DocPosition(line.id, menu.start);
    void atom(Map<String, Object?> node, {bool editing = true}) {
      caret = _insertBlock(edit, index, node, editing: editing);
      focus = !editing;
    }

    switch (item.action) {
      case SlashAction.turnInto:
        caret = turnInto(edit, index, item.type!, menu.start) ?? caret;
        if (item.type == BlockType.toggle) _open.add(_doc[index].path.last);
      case SlashAction.divider:
        atom(const {'type': 'horizontalRule'}, editing: false);
      case SlashAction.math:
        atom(const {
          'type': 'blockMath',
          'attrs': {'latex': ''},
        });
      case SlashAction.mermaid:
        atom(const {
          'type': 'codeBlock',
          'attrs': {'language': 'mermaid'},
          'content': [
            {'type': 'text', 'text': 'flowchart TD\n  A[Start] --> B[End]'},
          ],
        });
      case SlashAction.table:
        atom(newTable(3, 3));
      case SlashAction.pageLink || SlashAction.pageEmbed:
        replaceText(
          edit,
          index,
          menu.start,
          menu.start,
          _linkTrigger(item),
          _doc[index].inline.marksAt(menu.start),
        );
        caret = DocPosition(line.id, menu.start + _linkTrigger(item).length);
      case SlashAction.page || SlashAction.file:
        break;
      case SlashAction.dueDate:
        final (from, to) = _dueDate(edit, index, menu.start);
        _commit(edit, EditKind.other, before, DocSelection(from, to));
        return true;
    }
    _commit(edit, EditKind.other, before, DocSelection.collapsed(caret), focus: focus);
    if (item.action == SlashAction.page) unawaited(pages?.newSubPage(line.id));
    if (item.action == SlashAction.file) chooseFiles?.call();
    if (item.action case SlashAction.pageLink || SlashAction.pageEmbed) {
      final open = InlineMenu(
        kind: MenuKind.link,
        lineId: line.id,
        start: menu.start,
        trigger: _linkTrigger(item),
      );
      inlineMenu.value = open;
    }
    return true;
  }

  // Today's `📅 date` put in at `offset` of to-do line `index`, spaced from the text around
  // it, as the Calendar reads a due date; where the date is, to type over. A line with a
  // due date already gets no second one: that date is where.
  (DocPosition, DocPosition) _dueDate(Edit edit, int index, int offset) {
    const mark = '📅 ';
    const length = 10;
    final line = _doc[index];
    final text = line.text;
    final dated = RegExp(r'📅\s*\d{4}-\d{2}-\d{2}(?=\s|$)').allMatches(text).lastOrNull;
    if (dated != null) {
      return (DocPosition(line.id, dated.end - length), DocPosition(line.id, dated.end));
    }
    bool spaced(int at) => at < 0 || at >= text.length || text[at].trim().isEmpty;
    final lead = spaced(offset - 1) ? '' : ' ';
    final trail = spaced(offset) ? '' : ' ';
    final today = DateTime.now().toIso8601String().substring(0, length);
    replaceText(edit, index, offset, offset, '$lead$mark$today$trail', const []);
    final start = offset + lead.length + mark.length;
    return (DocPosition(line.id, start), DocPosition(line.id, start + length));
  }

  static String _linkTrigger(SlashItem item) =>
      item.action == SlashAction.pageEmbed ? embedTrigger : '[[';

  // The trigger and query typed become a link to `hit`, or, typed as `![[`, an embed of
  // it on its own line: `![[page]]` in the file.
  bool _linkPage(InlineMenu menu, String path) {
    final index = _doc.indexOf(menu.lineId);
    if (index < 0) return false;
    final line = _doc[index];
    final target = linkTarget(path);
    if (menu.embeds) {
      final before = _here;
      final edit = Edit(_doc);
      replaceText(edit, index, menu.start, menu.end.clamp(menu.start, line.length), '', const []);
      final caret = _insertBlock(edit, index, {
        'type': 'fileEmbed',
        'attrs': {'src': target, 'name': null},
      }, editing: false);
      _commit(edit, EditKind.other, before, DocSelection.collapsed(caret));
      return true;
    }
    final end = menu.end.clamp(menu.start, line.length);
    final edit = Edit(_doc)
      ..set(index, line.copyWith(inline: line.inline.splice(menu.start, end, _linkTo(path))));
    _commit(
      edit,
      EditKind.other,
      _here,
      DocSelection.collapsed(DocPosition(line.id, menu.start + 1)),
    );
    return true;
  }
}

// A wikilink to page `path`, as one atom.
Inline _linkTo(String path) => Inline([
  InlineRun(atomChar, const [], {
    'type': 'wikilink',
    'attrs': {'target': linkTarget(path), 'alias': null},
  }),
]);
