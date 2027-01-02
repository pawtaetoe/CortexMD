// A page's own sub-pages by title (docs/03 §4), for the rows its links to them show as and the
// rows after its text. Read as the page opens, and again when one of them changes.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../editor/model/linked_pages.dart';
import '../folder/folder_rows.dart';
import 'page_paths.dart';

// Vault changes this close together read the list once.
const _changesQuiet = Duration(milliseconds: 400);

@immutable
class SubPagesView {
  SubPagesView({this.loading = false, this.pages = const [], this.more = false, this.failure});

  final bool loading;
  final List<FolderRow> pages;
  // The page holds more than one read lists.
  final bool more;
  // Why the last read failed, in words.
  final String? failure;
  late final _byKey = {for (final page in pages) linkKey(plainPath(page.path)): page};

  FolderRow? linkedBy(String target) => _byKey[linkKey(target)];

  // Those not among `linked` (`linkedPages`), which show after the text.
  List<FolderRow> besides(Set<String> linked) => [
    for (final page in pages)
      if (!linked.contains(linkKey(plainPath(page.path)))) page,
  ];

  // Whether every sub-page is listed, so one not found is gone.
  bool get complete => !loading && !more && failure == null;
}

class SubPages {
  SubPages({required this.backend, required this.path, Stream<List<String>>? vaultChanges}) {
    _changes = vaultChanges?.listen(_changed);
  }

  final Backend backend;
  final String path;
  final view = ValueNotifier(SubPagesView(loading: true));
  StreamSubscription<List<String>>? _changes;
  Timer? _soon;
  var _reads = 0;
  var _disposed = false;

  void dispose() {
    _disposed = true;
    _changes?.cancel();
    _soon?.cancel();
    view.dispose();
  }

  // Whether a link to `target` names a page right inside this one, found or not.
  bool holds(String target) {
    final inside = '${linkKey(plainPath(path))}/';
    final key = linkKey(target);
    return key.startsWith(inside) && !key.substring(inside.length).contains('/');
  }

  void _changed(List<String> paths) {
    if (!paths.any((changed) => isWithin(changed, path) && changed != path)) return;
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
