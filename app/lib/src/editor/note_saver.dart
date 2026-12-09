// Debounced, one-at-a-time saves of the editor's body through app-core (docs/03 §2,
// "Editor Saves"), as the React app's noteSaver does:
// - Saves only after a real edit, so opening a note never rewrites it.
// - Each save starts from the note as loaded or last saved (rev compare-and-swap); app-core
//   merges writes made since, and a clean merge is shown when nothing changed meanwhile,
//   or else saved over again.
// - A conflict keeps the edits in a copy and shows the file as it is; a deleted note stops
//   saving.
// - Another app's change shows at once unless edits wait to be saved, which then merge it.
// - A note another app holds open (FILE_IN_USE) is tried again every few seconds.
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

sealed class SaveState {
  const SaveState();
}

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

// The edits went to `copy`, as another writer's overlapped them.
class SaveConflict extends SaveState {
  const SaveConflict(this.copy);

  final String copy;
}

// The note was deleted meanwhile; the edits went to `copy`.
class SaveDeleted extends SaveState {
  const SaveDeleted(this.copy);

  final String copy;
}

class SaveFailed extends SaveState {
  const SaveFailed(this.words);

  final String words;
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
  // The page's properties as edited; null when its frontmatter can't be read.
  final ValueNotifier<Map<String, Object?>?> properties;
  // The note's review block as last read or saved, for its threads.
  final ValueNotifier<String> review;

  NoteBase _base;
  // The frontmatter block as edited, saved with the body.
  String _frontmatter;
  // The document as read, whose Markdown is the body shown until the first save.
  String? _loadedJson;
  String? _shownBody;
  int _savedVersion;
  Timer? _timer;
  Future<void>? _running;
  var _again = false;
  var _closed = false;
  var _retrying = false;
  // A write of its own (a thread answered, a file put in) runs; saves wait for it.
  var _held = false;

  bool get _dirty => editor.version != _savedVersion || _frontmatter != _base.frontmatter;

  String? get _title => properties.value?['title'] as String?;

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
    if (_closed || _retrying || _held) return;
    _timer?.cancel();
    _timer = Timer(delay, flush);
  }

  // Saves now, or right after the save running.
  Future<void> flush() async {
    _timer?.cancel();
    if (_closed) return;
    final running = _running;
    if (running != null) {
      _again = true;
      return running;
    }
    if (!_dirty) return;
    final run = _run();
    _running = run;
    try {
      await run;
    } finally {
      _running = null;
    }
    if (_again) {
      _again = false;
      await flush();
    }
  }

  // Saves now after a failed save, as its Retry asks, without waiting for the next try.
  Future<void> retry() {
    _retrying = false;
    return flush();
  }

  // Saves what is left as the editor closes, without trying again after.
  Future<void> leave() {
    _retrying = false;
    return flush().whenComplete(() {
      _timer?.cancel();
      _closed = true;
      state.dispose();
      properties.dispose();
      review.dispose();
    });
  }

  // Runs `write` from the note as saved, edits flushed first and saves held meanwhile, then
  // shows the page it returns, as the React editor's answers to reviews do. Throws when
  // edits couldn't be saved first, or when `write` does.
  Future<void> exclusive(Future<PageDoc> Function(String rev) write) async {
    if (_closed || _held) throw StateError('Wait for the change running to finish.');
    await flush();
    if (_closed) return;
    if (_dirty) throw StateError('Your edits aren’t saved yet. Try again once they are.');
    _held = true;
    try {
      final page = await write(_base.rev);
      if (!_closed) _replaceWith(page);
    } finally {
      _held = false;
      if (!_closed && _dirty) schedule();
    }
  }

  void _replaceWith(PageDoc page) {
    _adopt(page.note);
    _show(page.docJson);
    _loadedJson = page.docJson;
    _shownBody = null;
    onSaved(page);
  }

  // Shows `page`, read again after another app changed it, unless edits wait to be saved
  // (the next save merges it then); true when it showed it.
  bool adoptExternal(PageDoc page) {
    if (_closed || _held || _running != null || _dirty || page.note.rev == _base.rev) {
      return false;
    }
    _adopt(page.note);
    _show(page.docJson);
    _loadedJson = page.docJson;
    _shownBody = null;
    return true;
  }

  void _adopt(NoteBase note) {
    _base = note;
    _frontmatter = note.frontmatter;
    properties.value = propertiesOf(note.properties);
    review.value = note.review;
  }

  void _show(String docJson) {
    editor.replaceDocument(
      EditorDocument.fromJson((jsonDecode(docJson) as Map).cast<String, Object?>()),
    );
    _savedVersion = editor.version;
  }

  // Markdown is worked out on a bridge worker, so a long page's save never stalls typing.
  Future<String> _bodyShown() async => _shownBody ??= await backend.pageMarkdown(_loadedJson!);

  Future<void> _run() async {
    final version = editor.version;
    final frontmatter = _frontmatter;
    final json = editor.toJsonString();
    final body = await backend.pageMarkdown(json);
    if (_closed) return;
    if (body == await _bodyShown() && frontmatter == _base.frontmatter) {
      _savedVersion = version;
      return;
    }
    _retrying = false;
    state.value = const SaveRunning();
    final SaveOutcome outcome;
    try {
      outcome = await backend.savePage(path, _base, frontmatter, body);
    } on Object catch (error) {
      _failed(error);
      return;
    }
    if (_closed) return;
    final note = outcome.note;
    // Property edits made while saving stay to be saved next.
    final edited = _frontmatter != frontmatter;
    switch (outcome.status) {
      case SaveStatus.saved:
        _base = note!;
        if (!edited) _adopt(note);
        _shownBody = body;
        _savedVersion = version;
        state.value = const SaveDone(merged: false);
        onSaved(PageDoc(path: path, title: _title, note: note, docJson: json));
      case SaveStatus.merged when editor.version == version && !edited:
        _adopt(note!);
        _shownBody = await backend.pageMarkdown(outcome.docJson!);
        if (_closed) return;
        _show(outcome.docJson!);
        state.value = const SaveDone(merged: true);
        onSaved(PageDoc(path: path, title: _title, note: note, docJson: outcome.docJson!));
      case SaveStatus.merged:
        // Edited meanwhile: keep the old base, so the next save merges against disk again.
        _again = true;
      case SaveStatus.conflict:
        _adopt(note!);
        _shownBody = await backend.pageMarkdown(outcome.docJson!);
        if (_closed) return;
        _show(outcome.docJson!);
        state.value = SaveConflict(outcome.copy!);
        onSaved(PageDoc(path: path, title: _title, note: note, docJson: outcome.docJson!));
      case SaveStatus.deleted:
        _closed = true;
        state.value = SaveDeleted(outcome.copy!);
    }
  }

  void _failed(Object error) {
    state.value = SaveFailed(failureWords(error));
    if (error is BridgeError && error.code == 'FILE_IN_USE' && !_closed) {
      _retrying = true;
      _timer?.cancel();
      _timer = Timer(inUseRetry, () {
        _retrying = false;
        flush();
      });
    }
  }
}

// Properties as app-core sends them (a JSON object), or null when unreadable.
Map<String, Object?>? propertiesOf(String? json) =>
    json == null ? null : (jsonDecode(json) as Map).cast<String, Object?>();
