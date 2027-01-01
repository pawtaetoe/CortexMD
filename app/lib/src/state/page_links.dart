// A page's Linked from and Mentioned in (docs/03 §4): the pages linking to it, and those
// naming it without a link, with each sentence. Read from app-core when the page's foot
// first shows, and again when the vault changes; Link it, Link all and their Undo write the
// other pages through app-core's writer.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/page_links.dart';
import 'notices.dart';

// Vault changes this close together read the lists once.
const _changesQuiet = Duration(milliseconds: 400);

@immutable
class PageLinksView {
  const PageLinksView({
    this.loading = true,
    this.failure,
    this.linking = const [],
    this.mentioning = const [],
    this.next,
    this.busy = const {},
  });

  final bool loading;
  // Why the lists couldn't be read, in words.
  final String? failure;
  final List<LinkingPage> linking;
  final List<MentioningPage> mentioning;
  // Where Mentioned in continues; null at its end.
  final int? next;
  // Pages a Link it or Link all is writing.
  final Set<String> busy;

  PageLinksView copyWith({
    bool? loading,
    String? failure,
    List<LinkingPage>? linking,
    List<MentioningPage>? mentioning,
    int? Function()? next,
    Set<String>? busy,
  }) => PageLinksView(
    loading: loading ?? this.loading,
    failure: failure,
    linking: linking ?? this.linking,
    mentioning: mentioning ?? this.mentioning,
    next: next == null ? this.next : next(),
    busy: busy ?? this.busy,
  );
}

class PageLinks {
  PageLinks({
    required this.backend,
    required this.path,
    required this.title,
    this.notices,
    Stream<List<String>>? vaultChanges,
  }) {
    _changes = vaultChanges?.listen((_) {
      _soon?.cancel();
      _soon = Timer(_changesQuiet, load);
    });
  }

  final Backend backend;
  final String path;
  // The page's title as it shows, for the words of a notice.
  final ValueListenable<String> title;
  final Notices? notices;
  final view = ValueNotifier(const PageLinksView());
  // Whether Mentioned in is unfolded, until the page closes; kept here as the foot is rebuilt
  // each time it scrolls into view.
  final mentionsOpen = ValueNotifier(false);
  StreamSubscription<List<String>>? _changes;
  Timer? _soon;
  var _reads = 0;

  void dispose() {
    _changes?.cancel();
    _soon?.cancel();
    view.dispose();
    mentionsOpen.dispose();
  }

  // Reads both lists afresh; the newest read wins.
  Future<void> load() async {
    final read = ++_reads;
    try {
      final (linking, mentions) = await (backend.linkedFrom(path), backend.mentions(path)).wait;
      if (read != _reads) return;
      view.value = view.value.copyWith(
        loading: false,
        linking: linking,
        mentioning: mentions.pages,
        next: () => mentions.next,
      );
    } on Object catch (error) {
      if (read != _reads) return;
      view.value = view.value.copyWith(loading: false, failure: failureWords(error));
    }
  }

  // The next pages of Mentioned in, after those shown.
  Future<void> showMore() async {
    final from = view.value.next;
    if (from == null) return;
    final read = _reads;
    try {
      final more = await backend.mentions(path, from: from);
      if (read != _reads) return;
      view.value = view.value.copyWith(
        mentioning: [...view.value.mentioning, ...more.pages],
        next: () => more.next,
      );
    } on Object catch (error) {
      notices?.error(failureWords(error));
    }
  }

  // Makes `mention` on `page` a link to this page, with Undo.
  Future<void> linkOne(MentioningPage page, Mention mention) => _linking({page.path}, () async {
    final change = await backend.linkMention(page.path, page.rev, mention.start, path);
    _done('Linked “${mention.name}” on ${page.title}.', [change]);
  });

  // Links every mention on every page, once `ask` agrees to the count of pages it changes.
  Future<void> linkAll(Future<bool> Function(int pages) ask) async {
    final int count;
    try {
      count = await backend.mentioningPageCount(path);
    } on Object catch (error) {
      notices?.error(failureWords(error));
      return;
    }
    if (count == 0 || !await ask(count)) return;
    final paths = {for (final page in view.value.mentioning) page.path};
    List<LinkedChange>? linked;
    await _linking(paths, () async => linked = await backend.linkAllMentions(path));
    final changes = linked;
    if (changes == null) return;
    if (changes.isEmpty) {
      notices?.say('No mention of “${title.value}” could be linked.');
      return;
    }
    final pages = changes.length == 1 ? '1 page' : '${changes.length} pages';
    final left = view.value.mentioning.isEmpty ? '' : ' Some are left in the list.';
    _done('Linked mentions of “${title.value}” on $pages.$left', changes);
  }

  Future<void> _linking(Set<String> paths, Future<void> Function() write) async {
    view.value = view.value.copyWith(busy: {...view.value.busy, ...paths});
    try {
      await write();
    } on Object catch (error) {
      notices?.error(failureWords(error));
    } finally {
      view.value = view.value.copyWith(busy: view.value.busy.difference(paths));
      await load();
    }
  }

  void _done(String words, List<LinkedChange> changes) {
    notices?.say(words, actionLabel: 'Undo', action: () => _undo(changes));
  }

  Future<void> _undo(List<LinkedChange> changes) async {
    try {
      await backend.undoLinks(changes);
    } on Object catch (error) {
      notices?.error(failureWords(error));
    }
    await load();
  }
}
