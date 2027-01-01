// The sub-pages an empty page lists under its line (docs/03 §4), by title. Read only while
// wanted, as a page with text doesn't list them, and again when one of them changes.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../folder/folder_rows.dart';
import 'page_paths.dart';

// Vault changes this close together read the list once.
const _changesQuiet = Duration(milliseconds: 400);

@immutable
class SubPagesView {
  const SubPagesView({this.pages = const [], this.more = false, this.failure});

  final List<FolderRow> pages;
  // The page holds more than one read lists.
  final bool more;
  // Why the last read failed, in words.
  final String? failure;
}

class SubPages {
  SubPages({required this.backend, required this.path, Stream<List<String>>? vaultChanges}) {
    _changes = vaultChanges?.listen(_changed);
  }

  final Backend backend;
  final String path;
  final view = ValueNotifier(const SubPagesView());
  StreamSubscription<List<String>>? _changes;
  Timer? _soon;
  var _wanted = false;
  var _reads = 0;
  var _disposed = false;

  void dispose() {
    _disposed = true;
    _changes?.cancel();
    _soon?.cancel();
    view.dispose();
  }

  // Whether the list shows; it is read each time it starts to.
  set wanted(bool wanted) {
    if (wanted == _wanted) return;
    _wanted = wanted;
    _soon?.cancel();
    if (wanted) unawaited(load());
  }

  void _changed(List<String> paths) {
    if (!_wanted || !paths.any((changed) => isWithin(changed, path))) return;
    _soon?.cancel();
    _soon = Timer(_changesQuiet, load);
  }

  // Reads the list afresh; the newest read wins, and a failed one keeps the pages shown.
  Future<void> load() async {
    final read = ++_reads;
    try {
      final listed = await backend.viewRows(path, filters: const [], sorts: const []);
      if (_disposed || read != _reads) return;
      view.value = SubPagesView(
        pages: inNameOrder([for (final row in listed.rows) FolderRow.of(row)], const []),
        more: listed.more,
      );
    } on Object catch (error) {
      if (_disposed || read != _reads) return;
      final shown = view.value;
      view.value = SubPagesView(pages: shown.pages, more: shown.more, failure: failureWords(error));
    }
  }
}
