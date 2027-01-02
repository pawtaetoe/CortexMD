// Debounced, one-at-a-time saves of the editor's body through app-core (docs/03 §2,
// "Editor Saves"), as the React app's noteSaver does:
// - Saves only after a real edit, so opening a note never rewrites it.
// - Each save starts from the note as loaded or last saved (rev compare-and-swap); app-core
//   merges writes made since, and a clean merge is shown when nothing changed meanwhile,
//   or else saved over again.
// - A conflict keeps the edits in a copy and shows the file as it is; a deleted note's edits go
//   on into its copy, whole each time. `copy` names it until the user has dealt with it.
// - Another app's change shows at once unless edits wait to be saved, which then merge it.
// - So does a write of the page's own (a file put in), unless something was typed meanwhile.
// - Neither these nor a merge show while an input method composes a word: `_held` waits for it.
// - A note another app holds open (FILE_IN_USE) is tried again every few seconds.
// - Edits still unsaved as the editor closes are handed back, for the page store to keep.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/app.dart';
import '../rust/api/page.dart';
import 'editor_controller.dart';
import 'model/document.dart';

const saveDelay = Duration(milliseconds: 800);
const inUseRetry = Duration(seconds: 5);
// The editor shows neither the note as saved nor as it is now, so whatever its text, the next
// save goes through app-core and shows the outcome.
const _neverSaved = -1;
const _unknownFailure = 'Something went wrong. Try again.';
const _writingNow = 'Wait for the change running to finish.';
const _closedFirst = 'The page closed first, so nothing was changed.';

// The copy app-core put text in, as its page was deleted or changed in the same places.
typedef KeptCopy = ({String path, bool deleted});

// What a page is left with: text that still isn't saved, a copy the user wasn't told of, and
// whether its last save found it gone.
typedef LeftBehind = ({UnsavedEdit? unsaved, KeptCopy? copy, bool gone});

sealed class SaveState {
  const SaveState();
}

// Nothing to say: nothing was saved yet, or the edits went to `NoteSaver.copy`, whose notice
// says so.
class SaveIdle extends SaveState {
  const SaveIdle();
}

class SaveRunning extends SaveState {
  const SaveRunning();
}

class SaveDone extends SaveState {
  const SaveDone({required this.merged});

  final bool merged;
}

class SaveFailed extends SaveState {
  const SaveFailed(this.words);

  final String words;
}

// What a page was left with that couldn't be saved, and the note it was typed over.
class UnsavedEdit {
  const UnsavedEdit({
    required this.path,
    required this.base,
    required this.frontmatter,
    required this.properties,
    required this.docJson,
    required this.words,
  });

  final String path;
  final NoteBase base;
  final String frontmatter;
  // Those in `frontmatter`; null when it can't be read.
  final Map<String, Object?>? properties;
  final String docJson;
  // Why the last save failed.
  final String words;

  String? get title => titleIn(properties);

  // The page as it was left.
  PageDoc get page => PageDoc(path: path, title: title, note: base, docJson: docJson);

  UnsavedEdit failedAgain(String words) => UnsavedEdit(
    path: path,
    base: base,
    frontmatter: frontmatter,
    properties: properties,
    docJson: docJson,
    words: words,
  );
}

class NoteSaver {
  NoteSaver({
    required this.path,
    required PageDoc page,
    required this.backend,
    required this.editor,
    required this.onSaved,
    this.delay = saveDelay,
  }) : _base = page.note,
       _frontmatter = page.note.frontmatter,
       _savedFrontmatter = page.note.frontmatter,
       _loadedJson = page.docJson,
       _savedVersion = editor.version,
       properties = ValueNotifier(propertiesOf(page.note.properties)),
       review = ValueNotifier(page.note.review);

  final String path;
  final Backend backend;
  final EditorController editor;
  // The page as just saved, for the pages kept in memory.
  final void Function(PageDoc page) onSaved;
  final Duration delay;
  final state = ValueNotifier<SaveState>(const SaveIdle());
  // The copy edits went to, until the user opens, compares or dismisses it; later saves leave
  // it, so it is apart from `state`.
  final copy = ValueNotifier<KeptCopy?>(null);
  // The page's properties as edited; null when its frontmatter can't be read.
  final ValueNotifier<Map<String, Object?>?> properties;
  // The note's review block as last read or saved, for its threads.
  final ValueNotifier<String> review;

  NoteBase _base;
  // The frontmatter block as edited, saved with the body.
  String _frontmatter;
  // As last read or saved: `_base`'s, or the copy's once the note was deleted.
  String _savedFrontmatter;
  // The document as read, whose Markdown is the body shown until the first save.
  String? _loadedJson;
  String? _shownBody;
  int _savedVersion;
  Timer? _timer;
  // The save running, and those it leads to.
  Future<void>? _running;
  var _again = false;
  var _closed = false;
  var _retrying = false;
  // A write of its own (a thread answered, a file put in) while it runs; saves wait for it.
  Future<void>? _writing;
  // The page as last read or written while a word was being composed, to show once that ends.
  PageDoc? _held;
  // This editor has written the note or its copy.
  var _wrote = false;
  // The last save found no page at `path`, whatever became of the copy's notice.
  var _gone = false;
  String? _failure;
  // The text as the page was left, whose editor is gone; null while it is open, or when
  // nothing was to be saved or written.
  String? _leftJson;

  bool get _dirty => editor.version != _savedVersion || _frontmatter != _savedFrontmatter;

  String? get title => titleIn(properties.value);

  // Why the last save failed, until one works.
  String? get failure => _failure;

  // Nothing was typed or saved here, so other text may take its place.
  bool get untouched => !_closed && _writing == null && !_dirty && !_wrote && !editor.composing;

  // Sets property `key` (removes it on null), saved with the body; app-core refuses a value
  // of the wrong shape, which throws.
  void setProperty(String key, Object? value) {
    if (_closed) return;
    final edited = backend.setProperties(path, _frontmatter, {key: value});
    _frontmatter = edited.frontmatter;
    properties.value = propertiesOf(edited.properties);
    schedule();
  }

  // Edits wait to be saved, or a save failed.
  bool get hasUnsaved => !_closed && _dirty;

  // Saves after a pause in edits.
  void schedule() {
    if (_closed || _retrying || _writing != null) return;
    _timer?.cancel();
    _timer = Timer(delay, flush);
  }

  // Saves now, or right after the save or write running; done once all typed so far was tried.
  Future<void> flush() {
    _timer?.cancel();
    _retrying = false;
    if (_closed) return Future.value();
    if (_writing case final writing?) return writing.then((_) => flush());
    if (_running case final running?) {
      _again = true;
      return running;
    }
    return _dirty ? _running = _saves() : Future.value();
  }

  // As `flush`, with a word still being composed taken in first; for more than a pause in typing.
  Future<void> flushComposed() {
    editor.endComposing();
    return flush();
  }

  Future<void> _saves() async {
    try {
      do {
        _again = false;
        try {
          await _run();
        } on Object catch (error) {
          _failed(error);
        }
      } while (_again && hasUnsaved);
    } finally {
      _running = null;
      landHeld();
    }
  }

  // Saves what is left as the editor closes, and gives back what the user must hear of.
  Future<LeftBehind> leave() async {
    if (hasUnsaved || _writing != null) _leftJson = editor.jsonToSave;
    // Its notice was in sight. A deleted page's may not have been, as the page goes with it.
    if (copy.value case KeptCopy(deleted: false)) copy.value = null;
    await flush();
    _timer?.cancel();
    final docJson = _leftJson;
    final unsaved = docJson == null || !hasUnsaved
        ? null
        : UnsavedEdit(
            path: path,
            base: _base,
            frontmatter: _frontmatter,
            properties: properties.value,
            docJson: docJson,
            words: _failure ?? _unknownFailure,
          );
    final left = (unsaved: unsaved, copy: copy.value, gone: _gone);
    _closed = true;
    state.dispose();
    copy.dispose();
    properties.dispose();
    review.dispose();
    return left;
  }

  // Shows text the page was left with, and saves it over the note it was typed over.
  void resume(UnsavedEdit edit) {
    _adopt(edit.base);
    _frontmatter = edit.frontmatter;
    properties.value = edit.properties;
    _shownBody = edit.base.body;
    _show(edit.docJson);
    _savedVersion = _neverSaved;
    _fail(edit.words);
    unawaited(flush());
  }

  // Runs `write` from the note as saved, edits flushed first and saves held meanwhile, then
  // shows the page it returns, as the React editor's answers to reviews do. Throws when
  // edits couldn't be saved first, when the editor closed before `write` began, or when `write`
  // does.
  Future<void> exclusive(Future<PageDoc> Function(String rev) write) async {
    if (_writing != null) throw StateError(_writingNow);
    // The page shown after `write` comes from disk, so links a click put in are saved first.
    if (editor.keepPlaced()) _savedVersion = _neverSaved;
    await flushComposed();
    if (_closed) throw StateError(_closedFirst);
    // Another write waited for the same save, and began first.
    if (_writing != null) throw StateError(_writingNow);
    if (_dirty) throw StateError('Your edits aren’t saved yet. Try again once they are.');
    final written = Completer<void>();
    _writing = written.future;
    try {
      final page = await write(_base.rev);
      if (_leftJson != null || _closed) {
        // What was typed is saved on its own, and merges with this.
        onSaved(page);
      } else if (_dirty) {
        // Typed meanwhile: it stays, and its save over the old base merges this in.
        _savedVersion = _neverSaved;
      } else {
        _showOrHold(page);
        onSaved(page);
      }
    } finally {
      _writing = null;
      written.complete();
      if (!_closed && _dirty) schedule();
      landHeld();
    }
  }

  // Shows `page`, read again after another app changed it, unless edits wait to be saved
  // (the next save merges it then).
  void adoptExternal(PageDoc page) {
    if (_closed || _writing != null || _running != null || _dirty) return;
    if (page.note.rev == _base.rev) {
      _held = null;
    } else {
      _showOrHold(page);
    }
  }

  // Shows `page`, or holds it while a word is being composed, whose text new rows would drop.
  void _showOrHold(PageDoc page) {
    if (editor.composing) {
      _held = page;
      return;
    }
    _held = null;
    _adopt(page.note);
    _show(page.docJson);
    _loadedJson = page.docJson;
    _shownBody = null;
  }

  // Shows the page held for a word being composed, once that is in the document or gone. With
  // edits to save, their save over the old base merges the page in and shows the outcome.
  void landHeld() {
    final page = _held;
    if (page == null || _closed || _writing != null || _running != null || editor.composing) return;
    if (_dirty) {
      _held = null;
      _savedVersion = _neverSaved;
      schedule();
    } else {
      _showOrHold(page);
    }
  }

  void _adopt(NoteBase note) {
    _base = note;
    _frontmatter = _savedFrontmatter = note.frontmatter;
    properties.value = propertiesOf(note.properties);
    review.value = note.review;
  }

  void _show(String docJson) {
    if (_leftJson == null) {
      editor.replaceDocument(
        EditorDocument.fromJson((jsonDecode(docJson) as Map).cast<String, Object?>()),
      );
    }
    _savedVersion = editor.version;
  }

  // Markdown is worked out on a bridge worker, so a long page's save never stalls typing.
  Future<String> _bodyShown() async => _shownBody ??= await backend.pageMarkdown(_loadedJson!);

  Future<void> _run() async {
    final version = editor.version;
    final frontmatter = _frontmatter;
    final json = _leftJson ?? editor.jsonToSave;
    final body = await backend.pageMarkdown(json);
    if (_savedVersion != _neverSaved &&
        body == await _bodyShown() &&
        frontmatter == _savedFrontmatter) {
      _savedVersion = version;
      // Typed back to what is saved after a failure.
      if (_failure != null) _done(const SaveIdle());
      return;
    }
    state.value = const SaveRunning();
    final outcome = await backend.savePage(path, _base, frontmatter, body);
    final note = outcome.note;
    // The page as it is now, when the save didn't leave it as typed.
    final disk = outcome.docJson;
    final diskBody = disk == null ? null : await backend.pageMarkdown(disk);
    // Property edits made while saving stay to be saved next.
    final edited = _frontmatter != frontmatter;
    _wrote = true;
    // Older than what the save found.
    _held = null;
    _gone = outcome.status == SaveStatus.deleted;
    if (outcome.copy case final path?) {
      copy.value = (path: path, deleted: outcome.status == SaveStatus.deleted);
    }
    switch (outcome.status) {
      case SaveStatus.saved:
        _base = note!;
        _savedFrontmatter = note.frontmatter;
        if (!edited) _adopt(note);
        _shownBody = body;
        _savedVersion = version;
        _done(const SaveDone(merged: false));
        onSaved(PageDoc(path: path, title: title, note: note, docJson: json));
      case _ when edited || editor.version != version:
        // Edited meanwhile: keep the old base, so the next save merges against disk again, or
        // puts all of it in the copy.
        _again = true;
        _savedVersion = _neverSaved;
      case SaveStatus.merged || SaveStatus.conflict:
        if (editor.composing) {
          // The old base stays, so the word's save merges this in again.
          _held = PageDoc(path: path, title: title, note: note!, docJson: disk!);
          _savedFrontmatter = frontmatter;
          _shownBody = body;
          _savedVersion = version;
        } else {
          _adopt(note!);
          _shownBody = diskBody;
          _show(disk!);
        }
        _done(
          outcome.status == SaveStatus.merged ? const SaveDone(merged: true) : const SaveIdle(),
        );
        onSaved(PageDoc(path: path, title: title, note: note, docJson: disk));
      case SaveStatus.deleted:
        // All of it is in the copy. The base stays, for the page to merge if it comes back.
        _savedFrontmatter = frontmatter;
        _shownBody = body;
        _savedVersion = version;
        _done(const SaveIdle());
    }
  }

  void _done(SaveState now) {
    _failure = null;
    state.value = now;
  }

  void _fail(String words) {
    _failure = words;
    state.value = SaveFailed(words);
  }

  void _failed(Object error) {
    _fail(failureWords(error));
    // Once left, the page store tries again.
    if (error is BridgeError && error.code == 'FILE_IN_USE' && _leftJson == null) {
      _retrying = true;
      _timer?.cancel();
      _timer = Timer(inUseRetry, flush);
    }
  }
}

// The title among a page's properties; null when it has none written as text.
String? titleIn(Map<String, Object?>? properties) => switch (properties?['title']) {
  final String title => title,
  _ => null,
};

// Properties as app-core sends them (a JSON object), or null when unreadable.
Map<String, Object?>? propertiesOf(String? json) =>
    json == null ? null : (jsonDecode(json) as Map).cast<String, Object?>();
