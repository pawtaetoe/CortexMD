// One page's Table or Kanban view (docs/03 §4 item 3): its sub-pages from the index, as
// filtered, sorted and grouped here, and property edits one after another. An edit shows at
// once; a failed one says so above the view, naming the page and property, and the index's
// value shows again.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../folder/folder_rows.dart';
import '../rust/api/views.dart';

enum FolderStatus { loading, ready, failed }

class FolderState {
  FolderState(this._backend, this.path) {
    sort.addListener(_reshape);
    filter.addListener(_reshape);
  }

  final Backend _backend;
  final String path;
  final status = ValueNotifier<FolderStatus>(FolderStatus.loading);
  // The rows as the index (and edits made here) have them, by title.
  final rows = ValueNotifier<List<FolderRow>>(const []);
  // The rows shown: filtered, then sorted.
  final shown = ValueNotifier<List<FolderRow>>(const []);
  final sort = ValueNotifier<FolderSort>(const FolderSort('title'));
  final filter = ValueNotifier<String>('');
  // The key the Kanban groups by.
  final group = ValueNotifier<String>('status');
  final failure = ValueNotifier<String?>(null);
  // The page holds more sub-pages than a view lists.
  var more = false;
  String readFailure = '';
  Future<void> _queue = Future.value();
  var _reading = 0;

  void dispose() {
    for (final notifier in [status, rows, shown, sort, filter, group, failure]) {
      notifier.dispose();
    }
  }

  void _reshape() => shown.value = sortRows(filterRows(rows.value, filter.value), sort.value);

  void _show(List<FolderRow> next) {
    rows.value = next;
    _reshape();
  }

  // Reads the sub-pages; the last rows stay until the next arrive.
  Future<void> load() async {
    final reading = ++_reading;
    try {
      final listed = await _backend.folderView(path);
      if (reading != _reading) return;
      more = listed.more;
      _show([for (final page in listed.pages) FolderRow.of(page)]);
      status.value = FolderStatus.ready;
    } on Object catch (error) {
      if (reading != _reading) return;
      readFailure = failureWords(error);
      if (status.value != FolderStatus.ready) status.value = FolderStatus.failed;
    }
  }

  // Pages changed elsewhere: read again when one of them is inside this page.
  void changed(Iterable<String> paths) {
    final inside = path.replaceFirst(RegExp(r'\.md$'), '/');
    if (paths.any((changed) => changed.startsWith(inside) || changed == path)) unawaited(load());
  }

  // Sets `key` of `row` to `value` (null removes it): shown at once, written in turn.
  Future<void> edit(FolderRow row, String key, Object? value) {
    failure.value = null;
    _show([
      for (final each in rows.value)
        if (each.path == row.path) each.withProperty(key, value) else each,
    ]);
    final done = _queue.then((_) async {
      try {
        await _backend.editProperties(row.path, [
          PropertyEdit(key: key, valueJson: value == null ? null : jsonEncode(value)),
        ]);
      } on Object catch (error) {
        failure.value =
            'Couldn’t change ${columnLabel(key)} of “${row.title}”. ${failureWords(error)}';
      }
      await load();
    });
    _queue = done;
    return done;
  }
}
