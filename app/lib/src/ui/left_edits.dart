// Asks before a sign-in or a new server address leaves unsynced edits to spaces and shared
// pages behind: once someone else signs in, or at another server, the app stops showing them.
import 'package:flutter/widgets.dart';

import '../core/backend.dart';
import '../rust/api/settings.dart';
import 'confirm.dart';

// The state after `change`, or null when the user went back and everything stayed as it was.
// A window that closed meanwhile goes back too, as no one could answer.
Future<ServerState?> askAboutLeftEdits(
  BuildContext context,
  Backend backend,
  Future<ServerState> change,
) async {
  final state = await change;
  final edits = state.leftEdits;
  if (edits == null) return state;
  final goOn = context.mounted && await _confirmLeaving(context, edits);
  final after = await backend.leaveEdits(goOn: goOn);
  return goOn ? after : null;
}

Future<bool> _confirmLeaving(BuildContext context, LeftEdits edits) {
  final LeftEdits(:user, :nextUser) = edits;
  final sameServer = edits.url == edits.nextUrl;
  final where = sameServer ? '' : ' at ${_host(edits.url)}';
  return confirm(
    context,
    title: switch (nextUser) {
      null => 'Switch to ${_host(edits.nextUrl)}?',
      final next when sameServer => 'Sign in as $next?',
      _ => 'Sign in to ${_host(edits.nextUrl)}?',
    },
    body:
        '$user ${_unsynced(edits.pages)} in ${listedNames(edits.places)}. If you go on, CortexMD '
        'stops showing those edits, even after $user signs in again. Nothing is deleted: their '
        'files stay on this device.\n\n'
        'To sync them first, cancel, then go online signed in as $user$where and answer any '
        'question about these pages.',
    action: nextUser == null ? 'Switch anyway' : 'Sign in anyway',
  );
}

String _host(String url) => Uri.tryParse(url)?.host ?? url;

// 0 pages when they couldn't be read, so there may be some.
String _unsynced(int pages) => switch (pages) {
  0 => 'may have unsynced edits',
  1 => 'has unsynced edits on 1 page',
  _ => 'has unsynced edits on $pages pages',
};

// Up to three names, else the first two and how many more.
String listedNames(List<String> names) {
  final shown = names.length > 3 ? [...names.take(2), '${names.length - 2} more'] : names;
  if (shown.length == 1) return shown.single;
  return '${shown.take(shown.length - 1).join(', ')} and ${shown.last}';
}
