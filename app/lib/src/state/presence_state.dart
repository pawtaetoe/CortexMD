// Who else is editing the spaces' pages (docs/06 §8, Presence; React's usePresence): asked
// for each space as the spaces are listed, then kept current by `presence` events. It also
// tells the server which space page this device edits, once per change.
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../rust/api/spaces.dart';
import 'page_paths.dart';

// "Alice is editing", "Alice and Bob are editing", "Alice, Bob and Carol are editing",
// "Alice, Bob and 2 others are editing".
String editingWords(List<PageEditor> editors) {
  final names = [for (final editor in editors) editor.name];
  return switch (names.length) {
    1 => '${names[0]} is editing',
    2 => '${names[0]} and ${names[1]} are editing',
    final count =>
      '${names[0]}, ${names[1]} and ${count == 3 ? names[2] : '${count - 2} others'} are editing',
  };
}

class PresenceState {
  // Asks who edits a space's pages; says which page this device edits.
  PresenceState(this._ask, this._say);

  final List<PageEditing> Function(String slug) _ask;
  final void Function(String? path) _say;
  // Space page path to the others editing it; only pages someone is editing. A change
  // replaces the map but keeps the other pages' lists, so a row's selector sees no change.
  final _editing = ValueNotifier<Map<String, List<PageEditor>>>(const {});
  var _slugs = const <String>[];
  String? _said;

  ValueListenable<Map<String, List<PageEditor>>> get editing => _editing;

  // The spaces as listed: each new list of slugs is asked again from the start.
  void spacesListed(List<SpaceInfo> spaces) {
    final slugs = [for (final space in spaces) space.slug];
    if (listEquals(slugs, _slugs)) return;
    _slugs = slugs;
    final next = <String, List<PageEditor>>{};
    for (final slug in slugs) {
      try {
        for (final page in _ask(slug)) {
          if (page.editors.isNotEmpty) next[page.path] = page.editors;
        }
      } on Object catch (error) {
        // Without it, dots show as heartbeats arrive.
        debugPrint('Couldn’t ask who is editing $slug: $error');
      }
    }
    if (!mapEquals(next, _editing.value)) _editing.value = next;
  }

  // A `presence` event's payload: `{ slug, path, users: [{ user, name }] }`.
  void heard(String payload) {
    final decoded = jsonDecode(payload);
    if (decoded is! Map || decoded['path'] is! String || decoded['users'] is! List) return;
    final path = decoded['path'] as String;
    // Only spaces' pages show who is editing them.
    if (!sideOf(path).startsWith('space:')) return;
    final editors = [
      for (final user in decoded['users'] as List)
        if (user is Map && user['user'] is String && user['name'] is String)
          PageEditor(user: user['user'] as String, name: user['name'] as String),
    ];
    final now = _editing.value;
    if (editors.isEmpty && !now.containsKey(path)) return;
    if (listEquals(editors, now[path])) return;
    _editing.value = {
      for (final entry in now.entries)
        if (entry.key != path) entry.key: entry.value,
      if (editors.isNotEmpty) path: editors,
    };
  }

  // The space page this device is editing, or null; a repeat says nothing.
  void editingHere(String? path) {
    if (path == _said) return;
    _said = path;
    try {
      _say(path);
    } on Object catch (error) {
      debugPrint('Couldn’t say what is being edited: $error');
    }
  }

  // Stops saying `path` is edited here, unless another page took over since.
  void leftEditing(String path) {
    if (_said == path) editingHere(null);
  }
}
