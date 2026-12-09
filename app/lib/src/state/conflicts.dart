// Conflict copies (docs/03 §2, Copies found later): which pages are copies and of what, and
// Compare with original…, which saves what was typed in the copy, then opens the page it was
// kept from with the Compare sheet over it.
import 'package:flutter/foundation.dart';

import '../rust/api/tree.dart';
import 'notices.dart';
import 'page_store.dart';
import 'sidebar_state.dart';

// A Compare sheet to show over `page` once it opens, for its copy `copy`.
typedef CompareAsk = ({String page, String copy});

class Conflicts {
  Conflicts({
    required this._sidebar,
    required this._pages,
    required this._notices,
    required this._writable,
    required this._open,
    required this.binned,
  });

  final SidebarState _sidebar;
  final PageStore _pages;
  final Notices _notices;
  final bool Function(String path) _writable;
  final Future<void> Function(String path, String title) _open;
  // A keep binned the copy: its tabs close, what is kept for it goes, the trees are read
  // again.
  final Future<void> Function(String copy) binned;

  // The page whose Compare sheet should open once it shows; the page clears it.
  final asked = ValueNotifier<CompareAsk?>(null);

  ConflictCopy? copyOf(String path) => _sidebar.conflictOf(path);

  String titleOf(String path) => _sidebar.titleOf(path) ?? 'Untitled';

  // Whether `copy` can be compared with its page and one of them kept: the page is still
  // beside it and the side takes changes.
  bool canCompare(String copy) => copyOf(copy)?.original != null && _writable(copy);

  // Compare with original…: saves the copy's edits, then opens its page with the sheet.
  Future<void> compareWithOriginal(String copy) async {
    final original = copyOf(copy)?.original;
    if (original == null) return;
    if (!await _pages.saveWithin(copy)) {
      _notices.error('Couldn’t save “${titleOf(copy)}”. Your edits are still here.');
      return;
    }
    asked.value = (page: original, copy: copy);
    await _open(original, titleOf(original));
  }
}
