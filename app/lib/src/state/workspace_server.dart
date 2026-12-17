part of 'workspace.dart';

// Joining a server, and making and leaving spaces.
mixin _WorkspaceServer on _WorkspaceCore {
  // A link pasted into Settings opens the Join sheet; throws when it isn't one.
  void offerJoin(String text) => joinLink.value = backend.people.readJoinLink(text);

  // Signs in at the link's server once the user confirmed: an invite or reset sets `password`,
  // a device link from another of the user's devices needs none. The sheet shows a failure.
  Future<void> join(JoinLink link, String password, String deviceName) async {
    if (link.device) {
      await backend.people.joinServerWithCode(link.server, link.code, deviceName);
    } else {
      await backend.people.joinServer(link.server, link.code, password, deviceName);
    }
    joinLink.value = null;
    await refreshTrees();
    notices.say(
      link.device
          ? 'Signed in to ${link.host}. Your synced pages show in the sidebar.'
          : link.reset
          ? 'Password changed. You’re signed in to ${link.host}.'
          : 'Joined ${link.host}. Its pages show in the sidebar.',
    );
  }

  // Makes a space and opens its section; its slug, or null when it failed (said).
  Future<String?> createSpace(String name) async {
    try {
      final space = await backend.createSpace(name);
      await refreshTrees();
      notices.say('Made the space ${space.name}.');
      return space.slug;
    } on Object catch (error) {
      notices.error('Couldn’t make the space. ${failureWords(error)}');
      return null;
    }
  }

  // Makes the Server page and its sub-pages into a new space, following its progress.
  Future<bool> makeSpace(String path, String name) async {
    spaceProgress.value = (0, 0);
    try {
      final space = await backend.makeSpace(path, name);
      await refreshTrees();
      notices.say('Made ${pageName(path)} into the space ${space.name}.');
      return true;
    } on Object catch (error) {
      notices.error('Couldn’t make ${pageName(path)} into a space. ${failureWords(error)}');
      return false;
    } finally {
      spaceProgress.value = null;
    }
  }

  // Moves back to personal: copies the space under a Server page, then archives it.
  Future<void> spaceToPersonal(SpaceInfo space) async {
    try {
      final path = await backend.spaceToPersonal(space.slug);
      await refreshTrees();
      notices.say(
        'Moved ${space.name} back to personal and archived the space.',
        actionLabel: 'Open',
        action: () => openPage(path, sidebar.titleOf(path) ?? space.name),
      );
    } on Object catch (error) {
      notices.error('Couldn’t move ${space.name} back. ${failureWords(error)}');
    }
  }
}
