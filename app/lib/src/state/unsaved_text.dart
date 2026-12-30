// What was typed and isn't saved yet: the savers of the pages open in an editor, and the text
// pages were left with, kept in memory and tried again until it is saved.
// - Each text is saved over the note it was typed over, so app-core merges what changed since.
// - Writes of one left page run one at a time, and the page opens again once they end, so two
//   savers never write the same text.
// - A window resized to a phone's width opens the page in a new editor before the first closes;
//   the first's text goes to it when nothing was typed there, and is saved on its own otherwise.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../editor/note_saver.dart';
import '../rust/api/page.dart';

// A page whose text isn't saved, by its title as typed; `words` say why its last save failed,
// null while none has.
typedef NotSaved = ({String path, String? title, String? words, bool open});

class UnsavedText {
  UnsavedText(
    this._backend, {
    required this._onSaved,
    required this._onGone,
    required this._onKept,
  });

  final Backend _backend;
  final void Function(PageDoc page) _onSaved;
  // Text went to a copy, as its page isn't there any more.
  final void Function(String path) _onGone;
  // Text left in a page couldn't be saved, and waits here.
  final void Function(UnsavedEdit edit) _onKept;
  // Text that was kept went into its page, or into `copy`.
  void Function(UnsavedEdit edit, KeptCopy? copy)? onLateSave;
  // A page, by its title as typed, was left with text in a copy the user wasn't told of.
  void Function(String path, String? title, KeptCopy copy)? onLeftCopy;

  // The pages whose last save failed, open or left.
  final failed = ValueNotifier<List<NotSaved>>(const []);

  // The savers of the pages open in an editor, the last opened last.
  final _savers = <NoteSaver>[];
  // Those of pages just left, saving a last time.
  final _leaving = <NoteSaver>{};
  final _kept = <UnsavedEdit>[];
  // The writes of left pages now running, by path.
  final _writes = <String, Future<void>>{};
  Timer? _retry;
  var _telling = false;
  var _disposed = false;

  // The saver of the page at `path` while it is open in an editor.
  NoteSaver? saverOf(String path) => _savers.where((saver) => saver.path == path).lastOrNull;

  // The text the page at `path` was left with.
  UnsavedEdit? keptAt(String path) => _kept.where((edit) => edit.path == path).firstOrNull;

  // The write of the page at `path` that opening it waits for, if any.
  Future<void>? writing(String path) => saverOf(path) == null ? _writes[path] : null;

  // Every page whose text isn't saved now.
  List<NotSaved> get now {
    NotSaved about(String path, String? title, String? words) =>
        (path: path, title: title, words: words, open: saverOf(path) != null);
    final pages = {for (final edit in _kept) edit.path: about(edit.path, edit.title, edit.words)};
    for (final saver in [..._leaving, ..._savers]) {
      if (!saver.hasUnsaved) continue;
      final path = saver.path;
      pages[path] = about(path, saver.title, saver.failure ?? pages[path]?.words);
    }
    return pages.values.toList();
  }

  // An editor opened a page.
  void opens(NoteSaver saver) {
    _savers.add(saver);
    saver.state.addListener(_tell);
    _tell();
  }

  // An editor closes: what is left in it is saved, or kept.
  void closes(NoteSaver saver) {
    _savers.remove(saver);
    saver.state.removeListener(_tell);
    _tell();
    if (!saver.hasUnsaved) {
      unawaited(_leave(saver));
      return;
    }
    _leaving.add(saver);
    _write(saver.path, _leave(saver));
  }

  // Gives an editor the text its page was left with, which it saves from then on.
  UnsavedEdit? take(String path) {
    if (_writes.containsKey(path)) return null;
    final edit = keptAt(path);
    if (edit == null) return null;
    _kept.remove(edit);
    _tell();
    return edit;
  }

  // Tries the page at `path` again now; done once it was saved or failed.
  Future<void> retry(String path) => Future.wait([_try(path), ?saverOf(path)?.flush()]);

  // Saves the pages `which` picks, open or left; false when some of their text still isn't.
  Future<bool> save(bool Function(String path) which) async {
    await Future.wait([
      for (final saver in _savers)
        if (which(saver.path)) saver.flushComposed(),
      for (final path in {..._writes.keys, for (final edit in _kept) edit.path})
        if (which(path)) _try(path),
    ]);
    // Of pages left meanwhile.
    await Future.wait([
      for (final MapEntry(key: path, value: write) in _writes.entries)
        if (which(path)) write,
    ]);
    return !now.any((page) => which(page.path));
  }

  Future<void> _leave(NoteSaver saver) async {
    // As typed; a save that overlaps takes the page's own.
    final title = saver.title;
    final (:unsaved, :copy, :gone) = await saver.leave();
    _leaving.remove(saver);
    if (unsaved != null) _kept.add(unsaved);
    if (_disposed) return;
    if (gone) _onGone(saver.path);
    if (copy != null) onLeftCopy?.call(saver.path, title, copy);
  }

  Future<void> _try(String path) {
    if (_writes[path] case final running?) return running;
    if (keptAt(path) == null) return Future.value();
    return _write(path, _saveKept(path));
  }

  // Runs `write`, which never throws, as one of those of the left page at `path`.
  Future<void> _write(String path, Future<void> write) {
    final before = _writes[path];
    late final Future<void> all;
    all = (before == null ? write : Future.wait([before, write])).then((_) {
      if (identical(_writes[path], all)) _settled(path);
    });
    return _writes[path] = all;
  }

  void _settled(String path) {
    _writes.remove(path);
    if (_disposed) return;
    if (keptAt(path) case final edit?) _onKept(edit);
    if (_kept.isNotEmpty) _retry ??= Timer(inUseRetry, _retryKept);
    _tell();
  }

  void _retryKept() {
    _retry = null;
    for (final path in {for (final edit in _kept) edit.path}) {
      unawaited(_try(path));
    }
  }

  Future<void> _saveKept(String path) async {
    for (final edit in _kept.where((edit) => edit.path == path).toList()) {
      await _save(edit);
    }
  }

  Future<void> _save(UnsavedEdit edit) async {
    final SaveOutcome outcome;
    try {
      final body = await _backend.pageMarkdown(edit.docJson);
      outcome = await _backend.savePage(edit.path, edit.base, edit.frontmatter, body);
    } on Object catch (error) {
      _kept[_kept.indexOf(edit)] = edit.failedAgain(failureWords(error));
      return;
    }
    _kept.remove(edit);
    if (_disposed) return;
    if (outcome.note case final note?) {
      _onSaved(
        PageDoc(
          path: edit.path,
          title: titleIn(propertiesOf(note.properties)),
          note: note,
          docJson: outcome.docJson ?? edit.docJson,
        ),
      );
    } else {
      _onGone(edit.path);
    }
    final copy = outcome.copy;
    onLateSave?.call(
      edit,
      copy == null ? null : (path: copy, deleted: outcome.status == SaveStatus.deleted),
    );
  }

  // Says which saves failed, once the frame being built is done, as editors open and close
  // while it is.
  void _tell() {
    if (_telling) return;
    _telling = true;
    scheduleMicrotask(() {
      _telling = false;
      if (_disposed) return;
      final pages = now.where((page) => page.words != null).toList();
      if (!listEquals(pages, failed.value)) failed.value = pages;
    });
  }

  void dispose() {
    _disposed = true;
    _retry?.cancel();
  }
}
