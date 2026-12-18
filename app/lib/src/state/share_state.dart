// The Share dialog's state for one Server page (docs/06 §10): who has access, its public
// links, and the people to pick from. A link's full address is held only while the dialog
// is open, shown once after it is made or given a new code, and never logged.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../rust/api/sharing.dart';

// Invite levels and link levels, as the dialog names them.
const inviteLevels = [('view', 'Can view'), ('comment', 'Can comment'), ('edit', 'Can edit')];
const linkLevels = [
  ('read', 'Read only'),
  ('comment', 'Read and comment'),
  ('write', 'Read, write and comment'),
];

String levelName(List<(String, String)> levels, String level) =>
    levels.where((each) => each.$1 == level).firstOrNull?.$2 ?? level;

final _email = RegExp(r'^[^@\s]+@[^@\s]+\.[^@\s]+$');

bool isEmail(String text) => _email.hasMatch(text.trim());

// A link's address made or renewed in this dialog, and the link's id.
@immutable
class ShownAddress {
  const ShownAddress(this.linkId, this.url);

  final String linkId;
  final String url;
}

class ShareState {
  ShareState(this._backend, this.path) {
    _open.add(this);
  }

  // The states of dialogs showing now, so an Undo from a closed one reaches the open ones.
  static final _open = <ShareState>{};

  final Backend _backend;
  final String path;
  final access = ValueNotifier<PageAccess?>(null);
  final links = ValueNotifier<PageLinkList?>(null);
  final people = ValueNotifier<List<PickPerson>>(const []);
  // The last change's failure, in words; null when none failed.
  final failure = ValueNotifier<String?>(null);
  // Why the page's sharing couldn't be read; null once it was.
  final readFailure = ValueNotifier<String?>(null);
  final address = ValueNotifier<ShownAddress?>(null);
  // The invite link made for a new guest when no email went out.
  final invite = ValueNotifier<SentInvite?>(null);
  final busy = ValueNotifier<bool>(false);

  var _closed = false;

  void dispose() {
    _closed = true;
    _open.remove(this);
    for (final notifier in [access, links, people, failure, readFailure, address, invite, busy]) {
      notifier.dispose();
    }
  }

  Future<void> load() async {
    readFailure.value = null;
    try {
      final (shares, listed) = await (_backend.pageAccess(path), _backend.pageLinks(path)).wait;
      access.value = shares;
      links.value = listed;
    } on ParallelWaitError<(PageAccess?, PageLinkList?), (AsyncError?, AsyncError?)> catch (error) {
      final first = error.errors.$1 ?? error.errors.$2;
      readFailure.value = failureWords(first?.error ?? error);
      return;
    }
    // The picker can wait; Share with alone when the server's people can't be read.
    unawaited(
      _backend.peopleToPick().then(
        (found) => people.value = found,
        onError: (Object _) => people.value = const [],
      ),
    );
  }

  Future<bool> _run(String doing, Future<void> Function() change) async {
    busy.value = true;
    failure.value = null;
    try {
      await change();
      return true;
    } on Object catch (error) {
      failure.value = 'Couldn’t $doing. ${failureWords(error)}';
      return false;
    } finally {
      busy.value = false;
    }
  }

  // Not shown once the dialog is closed, as an Undo can outlive it.
  Future<void> _reloadAccess() async {
    final fresh = await _backend.pageAccess(path);
    if (!_closed) access.value = fresh;
  }

  Future<void> _reloadLinks() async => links.value = await _backend.pageLinks(path);

  // Invites `person` (or a new guest at `email`) at `level`.
  Future<bool> share({PickPerson? person, String? email, required String level}) =>
      _run('share the page', () async {
        final user = person?.user;
        final shared = await _backend.sharePage(
          path,
          user: user,
          email: user == null ? person?.email ?? email : null,
          name: person?.name,
          level: level,
        );
        final sent = shared.invite;
        invite.value = sent != null && !sent.emailed ? sent : null;
        await _reloadAccess();
      });

  Future<bool> setLevel(DirectAccess person, String level) =>
      _run('change ${person.name}’s access', () async {
        await _backend.sharePage(path, user: person.user, level: level);
        await _reloadAccess();
      });

  Future<bool> unshare(DirectAccess person) => _run('remove ${person.name}', () async {
    await _backend.unsharePage(path, person.user);
    await _reloadAccess();
  });

  // Puts `person` back at their old level; throws when it fails. Works after the dialog closed,
  // and updates the dialog open on the page now, if any.
  Future<void> restore(DirectAccess person) async {
    await _backend.sharePage(path, user: person.user, level: person.level);
    for (final each in [..._open.where((state) => state.path == path)]) {
      await each._reloadAccess();
    }
  }

  Future<bool> createLink(NewLink link) => _run('make the link', () async {
    final made = await _backend.createLink(path, link);
    address.value = ShownAddress(made.link.id, made.url);
    await _reloadLinks();
  });

  // Makes the default link, read only for anyone who has it, and gives its address; null when
  // it couldn't be made.
  Future<String?> makeDefaultLink() async {
    final made = await createLink(const NewLink(level: 'read', scope: 'anyone'));
    return made ? address.value?.url : null;
  }

  Future<bool> newCode(PublicLink link) => _run('give the link a new code', () async {
    final made = await _backend.newLinkCode(path, link.id);
    address.value = ShownAddress(made.link.id, made.url);
    await _reloadLinks();
  });

  Future<bool> update(PublicLink link, LinkChange change) => _run('change the link', () async {
    await _backend.updateLink(path, link.id, change);
    await _reloadLinks();
  });

  Future<bool> revoke(PublicLink link) => _run('revoke the link', () async {
    await _backend.revokeLink(path, link.id);
    if (address.value?.linkId == link.id) address.value = null;
    await _reloadLinks();
  });

  // The address to copy: the one shown here, or the one this device kept.
  Future<String?> copyable(PublicLink link) async {
    final shown = address.value;
    if (shown != null && shown.linkId == link.id) return shown.url;
    String? url;
    await _run('copy the link', () async => url = await _backend.copyLink(link.id));
    return url;
  }
}

// A change of one setting, the others left as they are.
LinkChange linkChange({
  String? level,
  String? scope,
  bool? showPreview,
  bool setExpiry = false,
  int? expiresAt,
  bool setName = false,
  String? name,
  bool setPassword = false,
  String? password,
}) => LinkChange(
  level: level,
  scope: scope,
  showPreview: showPreview,
  setExpiry: setExpiry,
  expiresAt: expiresAt,
  setName: setName,
  name: name,
  setPassword: setPassword,
  password: password,
);
