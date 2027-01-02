// A page's Linked from (docs/03 §4): the pages linking to it. Read from app-core when the
// page's foot first shows, and again when the vault changes.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/page_links.dart';

// Vault changes this close together read the list once.
const _changesQuiet = Duration(milliseconds: 400);

@immutable
class PageLinksView {
  const PageLinksView({this.loading = true, this.failure, this.linking = const []});

  final bool loading;
  // Why the list couldn't be read, in words.
  final String? failure;
  final List<LinkingPage> linking;
}

class PageLinks {
  PageLinks({required this.backend, required this.path, Stream<List<String>>? vaultChanges}) {
    _changes = vaultChanges?.listen((_) {
      _soon?.cancel();
      _soon = Timer(_changesQuiet, load);
    });
  }

  final Backend backend;
  final String path;
  final view = ValueNotifier(const PageLinksView());
  StreamSubscription<List<String>>? _changes;
  Timer? _soon;
  var _reads = 0;

  void dispose() {
    _changes?.cancel();
    _soon?.cancel();
    view.dispose();
  }

  // Reads the list afresh; the newest read wins.
  Future<void> load() async {
    final read = ++_reads;
    try {
      final linking = await backend.linkedFrom(path);
      if (read != _reads) return;
      view.value = PageLinksView(loading: false, linking: linking);
    } on Object catch (error) {
      if (read != _reads) return;
      view.value = PageLinksView(
        loading: false,
        failure: failureWords(error),
        linking: view.value.linking,
      );
    }
  }
}
