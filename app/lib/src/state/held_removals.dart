// Pages that stay on this device until the user answers, as the server no longer has them: what
// app-core's `held-removals` event says, and its words.
import 'dart:convert';

// What waits on one side:
// - `name`: the space's or shared page's, when all of it is `gone` from the server.
// - `pages`, `files`: how many pages and other files the server no longer has.
// - `older`: how many pages the server has only in an older version.
typedef HeldRemovals = ({String side, String? name, int pages, int files, int older, bool gone});

extension HeldWords on HeldRemovals {
  int get count => pages + files + older;

  // `place` is the side's name in the sidebar.
  String title(String place) => switch (gone) {
    true => 'Keep the pages of “$place”?',
    false => 'Keep ${_listed(pages + older, files)}?',
  };

  String body(String place) => [
    '${summary(place)} ${_why()}',
    [
      if (gone)
        'If you keep them, they are copied to your Synced pages.'
      else
        'If you keep them, they go back on the server.',
      if (older > 0 && pages + files > 0)
        'If you use the server’s, the older versions replace yours and the rest are removed from '
            'this device.'
      else if (older > 0)
        'If you use the server’s, the older versions replace yours.'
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

  String _why() => gone || older > 0
      ? 'The server may have been restored from a backup or set up again.'
      : 'They may have been deleted on another device, or the server was restored or set up again.';
}

// The event's `{ side, name, pages, files, older, gone }`; null when it can't be read.
HeldRemovals? heldFrom(String payload) => switch (jsonDecode(payload)) {
  {
    'side': final String side,
    'name': final String? name,
    'pages': final int pages,
    'files': final int files,
    'older': final int older,
    'gone': final bool gone,
  } =>
    (side: side, name: name, pages: pages, files: files, older: older, gone: gone),
  _ => null,
};

String _listed(int pages, int files) =>
    [if (pages > 0) _counted(pages, 'page'), if (files > 0) _counted(files, 'file')].join(' and ');

String _counted(int count, String what) => count == 1 ? '1 $what' : '$count ${what}s';
