// One page's folder view (docs/03 §4 item 3): its saved views from the file beside it, the
// open one's sub-pages as vault-core filters and sorts them, and the changes made here. A
// change to a saved view is written to its file shortly after, in turn; with no saved views,
// the view shown is the page's own and its changes stay on screen. A property edit shows at
// once; a failed one says so above the view, naming the page and property, and the index's
// value shows again. A views file that can't be read is left as it is until a view changes.
// The page's own properties are columns even before a sub-page has one; adding, editing or
// deleting one waits for the views being written, then reads the file again.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../folder/folder_rows.dart';
import '../folder/property_types.dart';
import '../folder/saved_views.dart';
import '../rust/api/saved_views.dart';
import '../rust/api/views.dart';
import 'page_views.dart';
import 'property_schema.dart';

enum FolderStatus { loading, ready, failed }

// How long a view's changes wait before they are written, so typing writes once.
const saveDelay = Duration(milliseconds: 300);

class FolderState implements PropertyChanges {
  FolderState(this._backend, this.path, {required PageMode layout, this._openName = ''})
    : _wanted = layout,
      view = ValueNotifier(newView(pageViewName(layout), layout)),
      schema = PropertySchema(_backend, path) {
    schema.definitions.addListener(_listProperties);
  }

  final Backend _backend;
  final String path;
  // The page's own properties for its sub-pages, read with its views.
  final PropertySchema schema;
  final status = ValueNotifier<FolderStatus>(FolderStatus.loading);
  // The sub-pages the open view keeps, in its order.
  final rows = ValueNotifier<List<FolderRow>>(const []);
  // The view shown: a saved one, or the page's own while it has none.
  final ValueNotifier<SavedFolderView> view;
  // The saved views' names, and which is open (null for the page's own).
  final names = ValueNotifier<List<String>>(const []);
  final open = ValueNotifier<int?>(null);
  // Typed in the search box: kept to rows holding it, never saved.
  final search = ValueNotifier<String>('');
  // What in the views file couldn't be read, in plain words.
  final warnings = ValueNotifier<List<String>>(const []);
  final failure = ValueNotifier<String?>(null);
  // Every property the sub-pages have, for the filter, sort and show choices.
  final properties = ValueNotifier<List<String>>(const []);
  // Sub-pages before the filters; whether the page holds more than a view lists.
  var total = 0;
  var more = false;
  // Why the last read of the rows failed, so those shown may not be the ones asked for; null once
  // a read works.
  final readFailure = ValueNotifier<String?>(null);
  // Called when the open view's layout changes, to show the page in it.
  ValueChanged<PageMode>? onLayout;
  // Called when another saved view opens, with its name.
  ValueChanged<String>? onOpened;
  // Told why an edit failed once the view has closed, with no place above it to say so.
  ValueChanged<String>? onLateFailure;
  var _saved = <SavedFolderView>[];
  String? _rev;
  // The layout the page was opened in, until the views are first read.
  PageMode? _wanted;
  String _openName;
  Timer? _saveSoon;
  Future<void> _saving = Future.value();
  // Writes not yet done; the file's own change is not read back meanwhile.
  var _unsaved = 0;
  Future<void> _editing = Future.value();
  var _reading = 0;
  var _disposed = false;

  PageMode get layout => modeOf(view.value.layout);

  String layoutAt(int at) => _saved[at].layout;

  void dispose() {
    _disposed = true;
    if (_saveSoon?.isActive ?? false) {
      _saveSoon!.cancel();
      _write();
    }
    for (final notifier in [
      status,
      rows,
      view,
      names,
      open,
      search,
      warnings,
      failure,
      readFailure,
      properties,
    ]) {
      notifier.dispose();
    }
    schema.dispose();
  }

  // Reads the saved views, then the open one's rows.
  Future<void> load() async {
    // Try again: the rows are being read, no longer failed.
    if (status.value == FolderStatus.failed) status.value = FolderStatus.loading;
    try {
      final set = await _backend.folderViews(path);
      if (_disposed) return;
      _take(set);
    } on Object catch (error) {
      if (_disposed) return;
      warnings.value = ['Couldn’t read the saved views. ${failureWords(error)}'];
    }
    await query();
  }

  // The page opened in a layout no view has yet: the open view takes it; one that has it
  // opens; else the view last open shows.
  void _take(FolderViewSet set) {
    _saved = [...set.views];
    _rev = set.rev;
    warnings.value = set.warnings;
    schema.take(set.properties);
    _listNames();
    final wanted = _wanted;
    _wanted = null;
    if (_saved.isEmpty) {
      open.value = null;
      return;
    }
    var at = _saved.indexWhere((each) => each.name == _openName);
    if (at < 0) at = 0;
    final layout = wanted == null ? null : layoutNames[wanted];
    if (layout != null && _saved[at].layout != layout) {
      final other = _saved.indexWhere((each) => each.layout == layout);
      if (other >= 0) {
        at = other;
      } else {
        _show(at);
        change(_saved[at].withLayout(layout));
        return;
      }
    }
    _show(at);
  }

  void _show(int at) {
    open.value = at;
    view.value = _saved[at];
    onLayout?.call(layout);
  }

  // Reads the rows the open view keeps; the last rows stay until the next arrive.
  Future<void> query() async {
    if (_disposed) return;
    final reading = ++_reading;
    final shown = view.value;
    try {
      final listed = await _backend.viewRows(
        path,
        filters: _complete(shown),
        sorts: shown.sorts,
        search: search.value,
        previews: modeOf(shown.layout) == PageMode.gallery,
      );
      if (_disposed || reading != _reading) return;
      total = listed.total;
      more = listed.more;
      final next = inNameOrder([for (final row in listed.rows) FolderRow.of(row)], shown.sorts);
      rows.value = next;
      _learn(next);
      readFailure.value = null;
      status.value = FolderStatus.ready;
    } on Object catch (error) {
      if (_disposed || reading != _reading) return;
      final doing = search.value.isEmpty ? 'list the sub-pages' : 'search these pages';
      readFailure.value = 'Couldn’t $doing. ${failureWords(error)}';
      if (status.value != FolderStatus.ready) status.value = FolderStatus.failed;
    }
  }

  // Every property seen, so filtering a value out keeps its key choosable.
  final _seen = <String>{};

  void _learn(List<FolderRow> next) {
    _seen.addAll(tableColumns(next));
    _listProperties();
  }

  // The keys seen and the page's own properties, a renamed or deleted one no longer.
  void _listProperties() {
    if (_disposed) return;
    final known = orderColumns({..._seen, for (final each in schema.definitions.value) each.name});
    if (!listEquals(known, properties.value)) properties.value = known;
  }

  // The views file changed: taken when it isn't the one last written here.
  Future<void> _reload() async {
    try {
      final set = await _backend.folderViews(path);
      if (_disposed || _unsaved > 0 || set.rev == _rev) return;
      _take(set);
    } on Object catch (error) {
      if (!_disposed) warnings.value = ['Couldn’t read the saved views. ${failureWords(error)}'];
    }
    await query();
  }

  // Pages changed elsewhere: read again when one of them is inside this page, and the views
  // when their file changed and isn't being written from here.
  void changed(Iterable<String> paths) {
    final slug = path.replaceFirst(RegExp(r'\.md$'), '');
    if (_unsaved == 0 && paths.contains('$slug.views.yaml')) {
      unawaited(_reload());
      return;
    }
    if (paths.any((changed) => changed.startsWith('$slug/') || changed == path)) {
      unawaited(query());
    }
  }

  void typed(String text) {
    if (text == search.value) return;
    search.value = text;
    unawaited(query());
  }

  // Shows `next` as the open view, saved when it is a saved one; the rows are read again
  // when what they depend on changed.
  void change(SavedFolderView next) {
    final before = view.value;
    if (next == before) return;
    view.value = next;
    final at = open.value;
    if (at != null) {
      _saved[at] = next;
      _save();
    }
    if (next.layout != before.layout) onLayout?.call(layout);
    final reread =
        !listEquals(_complete(next), _complete(before)) ||
        !listEquals(next.sorts, before.sorts) ||
        (modeOf(next.layout) == PageMode.gallery) != (modeOf(before.layout) == PageMode.gallery);
    if (reread) unawaited(query());
  }

  List<FolderViewFilter> _complete(SavedFolderView view) => [
    for (final filter in view.filters)
      if (isComplete(filter)) filter,
  ];

  // The layout chosen outside the view (the page menu): the open view takes it.
  void chooseLayout(PageMode mode) {
    final name = layoutNames[mode];
    if (name == null || name == view.value.layout) return;
    change(view.value.withLayout(name));
  }

  // The layout of the saved view at `at`, open or not; a closed one is saved without opening.
  void chooseLayoutAt(int at, PageMode mode) {
    final name = layoutNames[mode];
    if (name == null || at < 0 || at >= _saved.length) return;
    if (at == open.value) return chooseLayout(mode);
    if (_saved[at].layout == name) return;
    _saved[at] = _saved[at].withLayout(name);
    _listNames();
    _save();
  }

  void openView(int at) {
    if (at == open.value || at < 0 || at >= _saved.length) return;
    _show(at);
    _openName = _saved[at].name;
    onOpened?.call(_openName);
    unawaited(query());
  }

  void _listNames() => names.value = [for (final each in _saved) each.name];

  // A new saved view in `layout`; the first takes the filters and sorts shown.
  void addView(PageMode layout) {
    final name = freeName(pageViewName(layout), names.value);
    final added = _saved.isEmpty
        ? view.value.withLayout(layoutNames[layout]!, name: name)
        : newView(name, layout);
    _saved.add(added);
    _listNames();
    _save();
    openView(_saved.length - 1);
  }

  // Why `name` can't name the view at `at`, or null when it can.
  String? nameProblem(int at, String name) {
    final trimmed = name.trim();
    if (trimmed.isEmpty) return 'Give the view a name.';
    for (var each = 0; each < _saved.length; each++) {
      if (each != at && _saved[each].name.trim().toLowerCase() == trimmed.toLowerCase()) {
        return 'Another view already has that name.';
      }
    }
    return null;
  }

  void rename(int at, String name) {
    if (nameProblem(at, name) != null) return;
    _saved[at] = _saved[at].copyWith(name: name.trim());
    _listNames();
    if (at == open.value) {
      view.value = _saved[at];
      _openName = _saved[at].name;
      onOpened?.call(_openName);
    }
    _save();
  }

  void duplicate(int at) {
    final copy = _saved[at].copyWith(name: freeName('${_saved[at].name} copy', names.value));
    _saved.insert(at + 1, copy);
    final shown = open.value;
    if (shown != null && shown > at) open.value = shown + 1;
    _listNames();
    _save();
    openView(at + 1);
  }

  // Removes the view at `at` and returns it, for `restore`.
  SavedFolderView delete(int at) {
    final wasOpen = open.value;
    final gone = _saved.removeAt(at);
    _listNames();
    _save();
    if (_saved.isEmpty) {
      open.value = null;
      view.value = gone.copyWith(name: pageViewName(modeOf(gone.layout)));
      _openName = '';
      onOpened?.call('');
    } else if (wasOpen == at) {
      open.value = null;
      openView(at.clamp(0, _saved.length - 1));
    } else if (wasOpen != null && wasOpen > at) {
      open.value = wasOpen - 1;
    }
    return gone;
  }

  // Puts a deleted view back where it was, and opens it; renamed if its name was taken since.
  // Once the page has closed, it goes into the file as the file is then; a refusal throws.
  Future<void> restore(int at, SavedFolderView gone) async {
    if (_disposed) return _restoreClosed(at, gone);
    final back = gone.copyWith(name: freeName(gone.name, names.value));
    _saved.insert(at.clamp(0, _saved.length), back);
    _listNames();
    _save();
    open.value = null;
    openView(at.clamp(0, _saved.length - 1));
  }

  Future<void> _restoreClosed(int at, SavedFolderView gone) async {
    await _saving;
    final set = await _backend.folderViews(path);
    final views = [...set.views];
    final back = gone.copyWith(name: freeName(gone.name, [for (final each in views) each.name]));
    views.insert(at.clamp(0, views.length), back);
    await _backend.saveFolderViews(path, views, rev: set.rev);
  }

  // Writes the saved views shortly, once for a run of changes.
  void _save() {
    if (!(_saveSoon?.isActive ?? false)) _unsaved++;
    _saveSoon?.cancel();
    _saveSoon = Timer(saveDelay, _write);
  }

  // Writes the views as they are now, after any write before; a failed one says so and
  // reads the file again.
  void _write() {
    final views = [..._saved];
    _saving = _saving.then((_) async {
      try {
        _rev = await _backend.saveFolderViews(path, views, rev: _rev);
        if (!_disposed) warnings.value = const [];
      } on Object catch (error) {
        if (_disposed) return;
        failure.value = 'Couldn’t save the views. ${failureWords(error)}';
        _unsaved = 0;
        await load();
      } finally {
        if (_unsaved > 0) _unsaved--;
      }
    });
  }

  // Waits for the views' writes, for tests and the bench.
  @visibleForTesting
  Future<void> get saved async {
    while (_saveSoon?.isActive ?? false) {
      await Future<void>.delayed(saveDelay);
    }
    await _saving;
  }

  // Sets `key` of `row` to `value` (null removes it): shown at once, written in turn.
  Future<void> edit(FolderRow row, String key, Object? value, {List<RelatedPage>? related}) =>
      editAll(row, {key: value}, related: related);

  // Sets `key` of `row` to what was typed in its cell, or says why that can't be kept.
  void editTyped(FolderRow row, String key, Typed typed) {
    if (typed.problem case final problem?) return _editFailed(row, key, problem);
    unawaited(edit(row, key, typed.value));
  }

  void _editFailed(FolderRow row, String key, String why) {
    final words = 'Couldn’t change ${columnLabel(key)} of “${row.title}”. $why';
    _disposed ? onLateFailure?.call(words) : failure.value = words;
  }

  // Sets each key of `changes` on `row` in one write; `related` for a single relation key. An
  // edit left in a cell as the view closed is only written.
  Future<void> editAll(FolderRow row, Map<String, Object?> changes, {List<RelatedPage>? related}) {
    if (!_disposed) {
      failure.value = null;
      rows.value = [
        for (final each in rows.value)
          if (each.path == row.path)
            changes.entries.fold(
              each,
              (shown, change) => shown.withProperty(change.key, change.value, related: related),
            )
          else
            each,
      ];
    }
    final done = _editing.then((_) async {
      try {
        await _backend.editProperties(row.path, [
          for (final MapEntry(:key, :value) in changes.entries)
            PropertyEdit(key: key, valueJson: value == null ? null : jsonEncode(value)),
        ]);
      } on Object catch (error) {
        _editFailed(row, changes.keys.first, failureWords(error));
      }
      await query();
    });
    _editing = done;
    return done;
  }

  @override
  ValueListenable<List<PropertyDefinition>> get definitions => schema.definitions;

  @override
  Future<bool> defineProperty(PropertyDefinition property) =>
      _changeProperties(() => schema.defineProperty(property));

  @override
  String? propertyNameProblem(String name, Iterable<String> others) =>
      schema.propertyNameProblem(name, others);

  // The page's own view, with no saved one to change in the file, follows here.
  @override
  Future<bool> renameProperty(String from, String to) => _changeProperties(() async {
    final done = await schema.renameProperty(from, to);
    if (done) {
      _seen.remove(from);
      if (!_disposed && open.value == null) view.value = view.value.withRenamed(from, to.trim());
    }
    return done;
  });

  @override
  Future<DeletedFolderProperty?> deleteProperty(String name) => _changeProperties(() async {
    final deleted = await schema.deleteProperty(name);
    if (deleted != null) {
      _seen.remove(name);
      if (!_disposed && open.value == null) view.value = view.value.without(name);
    }
    return deleted;
  });

  @override
  Future<bool> restoreProperty(DeletedFolderProperty deleted) =>
      _changeProperties(() => schema.restoreProperty(deleted));

  @override
  String? takeFailure() {
    if (_disposed) return null;
    final why = failure.value;
    failure.value = null;
    return why;
  }

  // Writes the views waiting first, so the file's rev stays this view's; then reads the
  // views and rows again. A refusal says why above the view.
  Future<T> _changeProperties<T>(Future<T> Function() change) async {
    failure.value = null;
    await saved;
    final result = await change();
    if (_disposed) return result;
    await load();
    if (schema.takeFailure() case final why?) failure.value = why;
    return result;
  }
}
