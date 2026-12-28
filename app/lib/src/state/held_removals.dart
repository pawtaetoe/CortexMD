// Pages that stay on this device until the user answers, as the server no longer has them: what
// app-core's `held-removals` event says, and its words.
import 'dart:convert';

import 'package:flutter/foundation.dart';

// What waits on one side:
// - `name`: the space's or shared page's, when all of it is `gone` from the server.
// - `pages`, `files`: how many pages and other files the server no longer has.
// - `older`: how many pages the server has only in an older version.
// - `list`: every one of them.
typedef HeldRemovals = ({
  String side,
  String? name,
  int pages,
  int files,
  int older,
  bool gone,
  List<HeldFile> list,
});

// A file that waits; `older` when the server has an older version of it.
typedef HeldFile = ({String path, bool older});

extension HeldWords on HeldRemovals {
  int get count => pages + files + older;

  // Whether `other` asks the same. Not `==`, which takes two lists of the same files as different.
  bool asksAs(HeldRemovals other) =>
      side == other.side &&
      name == other.name &&
      gone == other.gone &&
      count == other.count &&
      listEquals(list, other.list);

  // `place` is the side's name in the sidebar; a `guest` has no Synced pages of their own.
  String title(String place) => switch (gone) {
    true => 'Keep the pages of “$place”?',
    false => 'Keep ${_listed(pages + older, files)}?',
  };

  String body(String place, {bool guest = false}) => [
    '${summary(place)} ${_why()}',
    [
      if (gone)
        'If you keep them, they are copied to '
            '${guest ? 'a separate folder on this device' : 'your Synced pages'}.'
      else
        'If you keep them, they go back on the server.',
      if (older > 0 && pages + files > 0)
        'If you use the server’s, the older versions replace yours and the rest are removed from '
            'this device.'
      else if (older > 0)
        'If you use the server’s, the older versions replace yours.'
      else if (gone)
        'If you remove them, only edits that didn’t sync are copied there. The rest is deleted '
            'from this device.'
      else
        'If you remove them, they are deleted from this device.',
    ].join(' '),
    'Nothing changes until you choose.',
  ].join('\n\n');

  // One line for the notice.
  String summary(String place) {
    final removed = _listed(pages, files);
    if (gone) return '“$place” is no longer on the server. This device still has $removed of it.';
    final are = pages + files == 1 ? 'is' : 'are';
    return [
      if (pages + files > 0) '$removed in “$place” $are no longer on the server.',
      if (older > 0) 'The server has an older version of ${_counted(older, 'page')} in “$place”.',
    ].join(' ');
  }

  String get remove => older > 0 ? 'Use the server’s' : 'Remove them';

  String _why() => switch (gone) {
    true => 'You may no longer have access, or the server was restored or set up again.',
    false when older > 0 => 'The server may have been restored from a backup or set up again.',
    false =>
      'They may have been deleted on another device, or the server was restored or set up again.',
  };
}

// The event's `{ side, name, pages, files, older, gone, list: [{ path, older }] }`; null when it
// can't be read.
HeldRemovals? heldFrom(String payload) => switch (jsonDecode(payload)) {
  {
    'side': final String side,
    'name': final String? name,
    'pages': final int pages,
    'files': final int files,
    'older': final int older,
    'gone': final bool gone,
    'list': final List<dynamic> list,
  } =>
    (
      side: side,
      name: name,
      pages: pages,
      files: files,
      older: older,
      gone: gone,
      list: [
        for (final file in list)
          if (file case {'path': final String path, 'older': final bool older})
            (path: path, older: older),
      ],
    ),
  _ => null,
};

String _listed(int pages, int files) =>
    [if (pages > 0) _counted(pages, 'page'), if (files > 0) _counted(files, 'file')].join(' and ');

String _counted(int count, String what) => count == 1 ? '1 $what' : '$count ${what}s';
