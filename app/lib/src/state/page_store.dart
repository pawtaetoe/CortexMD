// Pages as the window last read them, one listenable per page, so a page another app
// changed updates in place and a page opened again shows at once; and what was typed and isn't
// saved, saved before the page menu reads or moves its files.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../editor/editor_controller.dart';
import '../editor/note_saver.dart';
import '../editor/page_changes.dart';
import '../rust/api/page.dart';
import 'page_paths.dart';
import 'property_schema.dart';
import 'unsaved_text.dart';

@immutable
sealed class PageState {
  const PageState();
}

class PageLoading extends PageState {
  const PageLoading();
}

class PageLoaded extends PageState {
  const PageLoaded(this.doc);

  final PageDoc doc;
}

class PageFailed extends PageState {
  const PageFailed(this.words);

  final String words;
}

// Pages kept in memory; the least recently opened go first.
const _inMemory = 32;

class PageStore {
  PageStore(this._backend);

  final Backend _backend;
  // In the order last watched, so the first is the least recent.
  final _pages = <String, ValueNotifier<PageState>>{};
  // What was typed in the pages open, or left with a save that failed.
  late final unsaved = UnsavedText(_backend, onSaved: saved, onGone: _gone, onKept: _kept);
  // A page's review block changed here, which no `vault-changed` event reports.
  VoidCallback? onReviewWritten;
  // The page whose title should take the cursor, selected, once it shows (Rename).
  final renaming = ValueNotifier<String?>(null);

  // Saves what was typed in `page` or its sub-pages, so a read of their files has it; false
  // when some of it couldn't be saved.
  Future<bool> saveWithin(String page) => unsaved.save((path) => isWithin(path, page));

  // Saves what was typed in every page, as before switching vaults.
  Future<bool> saveAll() => unsaved.save((_) => true);

  // The properties of the page at `path` while it is open; null otherwise, or when they
  // can't be read.
  Map<String, Object?>? propertiesOf(String path) => unsaved.saverOf(path)?.properties.value;

  // The editor of the page at `path` while it is open; null otherwise.
  EditorController? editorOf(String path) => unsaved.saverOf(path)?.editor;

  // Sets property `key` of the open page at `path` (removes it on null), saved with its body;
  // false when the page isn't open. Throws the BridgeError app-core refuses a value with.
  bool setProperty(String path, String key, Object? value) {
    final saver = unsaved.saverOf(path);
    if (saver == null) return false;
    saver.setProperty(key, value);
    return true;
  }

  // The properties each open page's parent gives its sub-pages, by the page's path.
  final _schemas = <String, PropertySchema>{};

  void showsSchema(String path, PropertySchema schema) => _schemas[path] = schema;

  void hidesSchema(String path, PropertySchema schema) {
    if (identical(_schemas[path], schema)) _schemas.remove(path);
  }

  // Those of the open page at `path`; null at the top level or when it isn't open.
  PropertySchema? schemaOf(String path) => _schemas[path];

  // A property the page menu asked the open page to change, or add and change; the page
  // clears it.
  final propertyAsked = ValueNotifier<({String path, String key})?>(null);

  void editProperty(String path, String key) {
    propertyAsked.value = null;
    propertyAsked.value = (path: path, key: key);
  }

  // Puts the cursor in the title of the page at `path`, selected, once it shows.
  void rename(String path) {
    renaming.value = null;
    renaming.value = path;
  }

  // A task line the page at `path` puts its caret on once shown, found by its words; the
  // page clears it.
  final reveal = ValueNotifier<({String path, String words})?>(null);

  // The page at `path`, read now if not kept, or once the text it was just left with is saved.
  ValueListenable<PageState> watch(String path) {
    final kept = _pages.remove(path);
    final page = kept ?? ValueNotifier<PageState>(const PageLoading());
    _pages[path] = page;
    if (_pages.length > _inMemory) _pages.remove(_pages.keys.first);
    final writing = page.value is PageLoaded && unsaved.writing(path) != null;
    if (writing) page.value = const PageLoading();
    if (kept == null || writing) _read(path, page);
    return page;
  }

  // Reads the page at `path` into the store; done once it shows or failed.
  Future<void> load(String path) async {
    final page = watch(path) as ValueNotifier<PageState>;
    if (page.value is PageLoading) await _settled(page);
  }

  // Reads again the pages at `paths` that are kept, as another app changed them.
  void changed(Iterable<String> paths) {
    for (final path in paths) {
      final page = _pages[path];
      if (page != null) _read(path, page);
    }
  }

  // Reads the page at `path` again, as a save found it gone. Once closed, it isn't shown from
  // memory meanwhile, as typing there would replace the copy.
  void _gone(String path) {
    final page = _pages[path];
    if (page == null) return;
    if (page.value is PageLoaded && unsaved.saverOf(path) == null) page.value = const PageLoading();
    unawaited(_read(path, page));
  }

  // Keeps `page` as the editor just saved it, so the page opened again shows the edits.
  void saved(PageDoc page) {
    final kept = _pages[page.path];
    if (kept != null) kept.value = PageLoaded(page);
    // Embeds of it elsewhere show the edits too.
    PageChanges.changed([page.path]);
  }

  Future<void> retry(String path) {
    final page = watch(path) as ValueNotifier<PageState>;
    page.value = const PageLoading();
    return _read(path, page);
  }

  // The text the page at `edit.path` was left with couldn't be saved: a page in sight shows it,
  // unless something was typed there since.
  void _kept(UnsavedEdit edit) {
    final page = _pages[edit.path];
    if (page == null || page.value is PageLoading) return;
    if (unsaved.saverOf(edit.path)?.untouched ?? true) page.value = PageLoaded(edit.page);
  }

  Future<void> _read(String path, ValueNotifier<PageState> page) async {
    // The text it was left with is saved first, and shows when it can't be.
    if (unsaved.writing(path) case final writing?) await writing;
    if (unsaved.saverOf(path) == null) {
      if (unsaved.keptAt(path) case final edit?) {
        page.value = PageLoaded(edit.page);
        return;
      }
    }
    try {
      page.value = PageLoaded(await _backend.readPage(path));
    } on Object catch (error) {
      page.value = PageFailed(failureWords(error));
    }
  }

  Future<void> _settled(ValueNotifier<PageState> page) {
    if (page.value is! PageLoading) return Future.value();
    final done = Completer<void>();
    void settle() {
      if (page.value is PageLoading) return;
      page.removeListener(settle);
      done.complete();
    }

    page.addListener(settle);
    return done.future;
  }

  void dispose() => unsaved.dispose();
}
