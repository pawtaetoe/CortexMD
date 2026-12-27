// The notices over the main area (React's App notices): the chosen vault couldn't open so
// another did, the vault is on a network drive, pages opening the vault renamed or left
// out, and spaces this device lost access to. Each stays until dismissed; the network one
// is dismissed for good per vault on this device.
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/device_store.dart';
import '../rust/api/vaults.dart';
import 'held_removals.dart';
import 'page_paths.dart';

// A space taken away from this device: `kept` counts the unsynced edits kept under
// `orphaned/<slug>`.
class RemovedSpace {
  const RemovedSpace(this.slug, this.name, this.kept);

  final String slug;
  final String name;
  final int kept;
}

// A page the server doesn't take until its text is changed: `reason` in the server's words,
// `copy` when it is the conflict copy the user's text went to.
class UnsavedPage {
  const UnsavedPage(this.path, this.reason, {this.copy = false});

  final String path;
  final String reason;
  final bool copy;
}

// What opening the vault renamed and left out.
class VaultRenames {
  const VaultRenames(this.renamed, this.tooLong, this.kept);

  final List<RenamedPage> renamed;
  final List<String> tooLong;
  final List<KeptName> kept;

  bool get isEmpty => renamed.isEmpty && tooLong.isEmpty && kept.isEmpty;
}

// Try again on the fallback notice: not pressed, opening the saved folder, or why it still
// couldn't.
sealed class FallbackRetry {
  const FallbackRetry();
}

class RetryReady extends FallbackRetry {
  const RetryReady();
}

class RetryOpening extends FallbackRetry {
  const RetryOpening();
}

class RetryRefused extends FallbackRetry {
  const RetryRefused(this.words);

  final String words;
}

class VaultNotices {
  VaultNotices(this._device);

  final DeviceStore _device;
  String _root = '';
  // The open vault's folder name, for the fallback and network words.
  var name = '';

  final fallback = ValueNotifier<FallbackVault?>(null);
  final fallbackRetry = ValueNotifier<FallbackRetry>(const RetryReady());
  final network = ValueNotifier<bool>(false);
  final renames = ValueNotifier<VaultRenames?>(null);
  final removedSpaces = ValueNotifier<List<RemovedSpace>>(const []);
  final unsaved = ValueNotifier<List<UnsavedPage>>(const []);
  final held = ValueNotifier<List<HeldRemovals>>(const []);

  String get _networkKey => 'networkNotice:$_root';

  // Takes what the vault said on opening.
  void opened(VaultFacts facts, String name) {
    _root = facts.root ?? '';
    this.name = name;
    fallback.value = facts.fallback;
    network.value = facts.network && _device.read(_networkKey) != true;
    final said = VaultRenames(facts.renamed, facts.tooLong, facts.kept);
    renames.value = said.isEmpty ? null : said;
  }

  void dismissFallback() => fallback.value = null;

  // Tries the saved folder again with `reopen`, one at a time. On success the window starts
  // over and its notices are read afresh, so only a failure is kept here.
  Future<void> retryFallback(Future<void> Function() reopen) async {
    if (fallbackRetry.value is RetryOpening) return;
    fallbackRetry.value = const RetryOpening();
    try {
      await reopen();
    } on Object catch (error) {
      fallbackRetry.value = RetryRefused(failureWords(error));
    }
  }

  void dismissNetwork() {
    _device.write(_networkKey, true);
    network.value = false;
  }

  void dismissRenames() => renames.value = null;

  // The `space-removed` event's `{ slug, name, kept }`; a space removed again replaces its
  // notice.
  void spaceRemoved(String payload) {
    final Object? json;
    try {
      json = jsonDecode(payload);
    } on FormatException {
      return;
    }
    if (json case {'slug': final String slug, 'name': final String name}) {
      final kept = switch (json['kept']) {
        final int count => count,
        _ => 0,
      };
      removedSpaces.value = [
        for (final space in removedSpaces.value)
          if (space.slug != slug) space,
        RemovedSpace(slug, name, kept),
      ];
    }
  }

  void dismissSpace(String slug) => removedSpaces.value = [
    for (final space in removedSpaces.value)
      if (space.slug != slug) space,
  ];

  // The `unsaved-pages` event's `{ side, pages: [{ path, reason, copy }] }`, every one of that
  // side.
  void unsavedHeard(String payload) {
    if (jsonDecode(payload) case {'side': final String side, 'pages': final List<dynamic> pages}) {
      unsaved.value = [
        for (final page in unsaved.value)
          if (sideOf(page.path) != side) page,
        for (final page in pages)
          if (page case {'path': final String path, 'reason': final String reason})
            UnsavedPage(path, reason, copy: page['copy'] == true),
      ];
    }
  }

  // The `held-removals` event: what waits on its side now, if anything.
  void heldHeard(String payload) {
    final heard = heldFrom(payload);
    if (heard == null) return;
    held.value = [
      for (final waiting in held.value)
        if (waiting.side != heard.side) waiting,
      if (heard.count > 0) heard,
    ];
  }

  void dispose() {
    held.dispose();
    fallback.dispose();
    fallbackRetry.dispose();
    network.dispose();
    renames.dispose();
    removedSpaces.dispose();
    unsaved.dispose();
  }
}

// Refusals by the end of the server's words, as the web view says them (`SAVE_REFUSALS` in
// src/webview/problems.js).
const saveRefusals = {
  "only its owner can change a page's id or write policy": 'Only the page’s owner can change its “id” or “write_policy”. Find the lines near the top of the page that start with those words. Remove any you added, and put the others back as they were.',
  "a link to a page its owner hasn't shared would stop being a link there": 'A link on this page would stop working where you put it. Leave a space between it and any web address, and keep it out of code, formulas and footnotes. If it still can’t be saved, undo your last change near the link.',
  'this page is too large for a guest to save; its owner can':
      'This page is too large to save here. Shorten it.',
  'this page took too long to check for a guest to save; its owner can':
      'The server took too long to check this page. Shorten it, or undo your last change.',
};

// The end of the server's words for a name it has in another spelling, and what sync says
// then. The web view has no such refusal.
const nameTaken = 'already exists';
const nameTakenWords =
    'The server already has a page or folder with this name, written differently, for example '
    'in other capital letters. Rename this page, or the page it is in.';

// Why the page `name` stays unsynced and what to do. The owner's version is on the page
// itself when the user's went to a copy.
String unsavedSummary(UnsavedPage page, String name) {
  final refusal = saveRefusals.entries
      .where((each) => page.reason.endsWith(each.key))
      .map((each) => each.value)
      .firstOrNull;
  final reason = refusal ?? (page.reason.endsWith(nameTaken) ? nameTakenWords : null);
  return [
    page.copy
        ? 'The page changed on the server too, so your version is kept in “$name”, which hasn’t synced.'
        : 'Your changes to “$name” haven’t synced. They are kept on this device.',
    reason ?? 'The server can’t store it as it is now. Undo your last change to it.',
  ].join(' ');
}

String fallbackSummary(FallbackVault gone, String name) =>
    'Couldn’t open “${gone.name}”, so CortexMD opened “$name” instead. ${gone.reason}';

String networkSummary(String name) =>
    '“$name” is on a network drive. CortexMD doesn’t support notes folders there: edits can be lost '
    'if the connection drops or another computer changes the same files. To keep them safe, '
    'move the folder to a drive in this computer.';

// vault-core's reason for a file whose name ends in .md with capital letters.
const _miscased = 'miscasedExtension';

// Why a page was left out: it kept a name some systems don't allow, or its name ends in .md
// with capital letters (`.MD`), which CortexMD doesn't open.
String keptReason(String reason) => switch (reason) {
  _miscased => 'its name doesn’t end in a lowercase .md; rename it to open it',
  'inUse' => 'open in another app',
  'noPermission' => 'CortexMD isn’t allowed to change it',
  'noFreeName' => 'every other name for it is taken',
  _ => 'renaming it didn’t work',
};

// What opening the vault renamed or left out, in words (React's renamedSummary).
String renamedSummary(VaultRenames said) {
  final words = <String>[];
  final renamed = said.renamed;
  if (renamed.isNotEmpty) {
    final pages = renamed.length == 1
        ? 'A page was renamed'
        : '${renamed.length} pages were renamed';
    final links = renamed.every((page) => page.linksUpdated)
        ? 'Links to them were updated.'
        : 'Some links still use the old names, so they lead nowhere: search for an old name '
              'to find and fix them.';
    words.add('$pages because some systems don’t allow their old names. $links');
  }
  final tooLong = said.tooLong;
  if (tooLong.isNotEmpty) {
    final one = tooLong.length == 1;
    final them = one ? 'it' : 'them';
    final pages = one ? 'A page is' : '${tooLong.length} pages are';
    words.add(
      '$pages left out because the folders above $them have names too long for some systems '
      'to hold $them. Shorten a folder’s name to bring $them in.',
    );
  }
  final miscased = said.kept.where((page) => page.reason == _miscased).length;
  if (miscased > 0) {
    words.add(
      miscased == 1
          ? 'A page is left out because its name ends in .md with capital letters. Rename it to '
                'end in a lowercase .md to open it.'
          : '$miscased pages are left out because their names end in .md with capital letters. '
                'Rename them to end in a lowercase .md to open them.',
    );
  }
  final kept = [
    for (final page in said.kept)
      if (page.reason != _miscased) page,
  ];
  if (kept.isNotEmpty) {
    words.add(
      kept.length == 1
          ? 'A page keeps a name some systems don’t allow, for the reason beside it. It’s '
                'tried again each time the folder opens.'
          : '${kept.length} pages keep names some systems don’t allow, for the reasons beside '
                'them. They’re tried again each time the folder opens.',
    );
  }
  return words.join(' ');
}
