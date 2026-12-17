part of 'backend.dart';

// Sharing and spaces: who has access, links, members, and who is editing.
abstract interface class SpacesBackend {
  // The Share dialog (docs/06 §10): who has access, invites and public links.
  Future<PageAccess> pageAccess(String path);

  Future<SharedWithPerson> sharePage(
    String path, {
    String? user,
    String? email,
    String? name,
    required String level,
  });

  Future<void> unsharePage(String path, String user);

  // What moving `path` to `to` (its Server path after, or `local`) does to its access.
  Future<AccessImpact> shareImpact(String path, String to);

  Future<List<PickPerson>> peopleToPick();

  Future<PageLinkList> pageLinks(String path);

  // A new link with its full address, shown this once and never logged.
  Future<IssuedLink> createLink(String path, NewLink link);

  // The address this device kept for link `id`.
  Future<String> copyLink(String id);

  Future<PublicLink> updateLink(String path, String id, LinkChange change);

  Future<IssuedLink> newLinkCode(String path, String id);

  Future<void> revokeLink(String path, String id);

  // The user's own pages with shares or links, for their badges.
  List<SharedMark> sharedMarks();

  // Spaces (docs/06 §2, §6, §8).
  List<SpaceInfo> spaces();

  Future<SpaceInfo> createSpace(String name);

  Future<List<SpaceMember>> spaceMembers(String slug);

  Future<AddedMember> addSpaceMember(
    String slug, {
    String? user,
    String? email,
    String? name,
    required String role,
  });

  Future<void> setSpaceRole(String slug, String user, String role);

  Future<void> removeSpaceMember(String slug, String user);

  // Makes the Server page and its sub-pages into a new space.
  Future<SpaceInfo> makeSpace(String path, String name);

  // Copies the space under a new Server page, then archives it; that page's path.
  Future<String> spaceToPersonal(String slug);

  Future<List<SpaceChange>> spaceChanges(String slug, {String? before});

  Future<ChangeDiff> spaceChangeDiff(String path, String commit);

  // A space owner's changes: its name, what members' agents may do (`read_write`,
  // `read_only` or `none`), a new owner, and deleting it for everyone.
  Future<void> renameSpace(String slug, String name);

  Future<void> setSpaceAgents(String slug, String agents);

  Future<void> transferSpace(String slug, String user);

  Future<void> deleteSpace(String slug);

  // The space or shared page this device is editing, or null; its members see it.
  void setEditing(String? path);

  // Who else is editing which pages of the space now; later changes come as `presence`
  // events.
  List<PageEditing> spacePresence(String slug);
}

mixin _RustSpaces implements Backend {
  CortexApp get _app;

  @override
  Future<PageAccess> pageAccess(String path) => _app.pageAccess(path: path);

  @override
  Future<SharedWithPerson> sharePage(
    String path, {
    String? user,
    String? email,
    String? name,
    required String level,
  }) => _app.sharePage(path: path, user: user, email: email, name: name, level: level);

  @override
  Future<void> unsharePage(String path, String user) => _app.unsharePage(path: path, user: user);

  @override
  Future<AccessImpact> shareImpact(String path, String to) => _app.shareImpact(path: path, to: to);

  @override
  Future<List<PickPerson>> peopleToPick() => _app.peopleToPick();

  @override
  Future<PageLinkList> pageLinks(String path) => _app.pageLinks(path: path);

  @override
  Future<IssuedLink> createLink(String path, NewLink link) =>
      _app.createLink(path: path, link: link);

  @override
  Future<String> copyLink(String id) => _app.copyLink(id: id);

  @override
  Future<PublicLink> updateLink(String path, String id, LinkChange change) =>
      _app.updateLink(path: path, id: id, change: change);

  @override
  Future<IssuedLink> newLinkCode(String path, String id) => _app.newLinkCode(path: path, id: id);

  @override
  Future<void> revokeLink(String path, String id) => _app.revokeLink(path: path, id: id);

  @override
  List<SharedMark> sharedMarks() => _app.sharedMarks();

  @override
  List<SpaceInfo> spaces() => _app.spaces();

  @override
  Future<SpaceInfo> createSpace(String name) => _app.createSpace(name: name);

  @override
  Future<List<SpaceMember>> spaceMembers(String slug) => _app.spaceMembers(slug: slug);

  @override
  Future<AddedMember> addSpaceMember(
    String slug, {
    String? user,
    String? email,
    String? name,
    required String role,
  }) => _app.addSpaceMember(slug: slug, user: user, email: email, name: name, role: role);

  @override
  Future<void> setSpaceRole(String slug, String user, String role) =>
      _app.setSpaceRole(slug: slug, user: user, role: role);

  @override
  Future<void> removeSpaceMember(String slug, String user) =>
      _app.removeSpaceMember(slug: slug, user: user);

  @override
  Future<SpaceInfo> makeSpace(String path, String name) => _app.makeSpace(path: path, name: name);

  @override
  Future<String> spaceToPersonal(String slug) => _app.spaceToPersonal(slug: slug);

  @override
  Future<List<SpaceChange>> spaceChanges(String slug, {String? before}) =>
      _app.spaceChanges(slug: slug, before: before);

  @override
  Future<ChangeDiff> spaceChangeDiff(String path, String commit) =>
      _app.spaceChangeDiff(path: path, commit: commit);

  @override
  Future<void> renameSpace(String slug, String name) => _app.renameSpace(slug: slug, name: name);

  @override
  Future<void> setSpaceAgents(String slug, String agents) =>
      _app.setSpaceAgents(slug: slug, agents: agents);

  @override
  Future<void> transferSpace(String slug, String user) =>
      _app.transferSpace(slug: slug, user: user);

  @override
  Future<void> deleteSpace(String slug) => _app.deleteSpace(slug: slug);

  @override
  void setEditing(String? path) => _app.setEditing(path: path);

  @override
  List<PageEditing> spacePresence(String slug) => _app.spacePresence(slug: slug);
}
