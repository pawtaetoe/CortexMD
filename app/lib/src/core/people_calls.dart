// What the window asks about people (docs/06 §3, §11; docs/03 §4): invite and password-reset
// links opened or pasted, Forgot password, the server's people for its admin, and the user's
// Share with people. Invite links are shown to copy, never logged; nor are passwords.
import '../rust/api/app.dart';
import '../rust/api/people.dart';
import '../rust/api/settings.dart';

abstract interface class PeopleCalls {
  // The link another app opened, once; null when none waits. A bad one throws, saying why.
  JoinLink? takeJoinLink();

  // A link pasted into Settings, read as an opened one is.
  JoinLink readJoinLink(String text);

  // A link this app was started with.
  void joinLinkArrived(String text);

  // Sets the password the link's code allows and signs in at its server; a used or expired
  // code changes nothing.
  Future<ServerState> joinServer(String server, String code, String password, String deviceName);

  // Signs in at `server` with a code from another of the user's devices; no password is set.
  Future<ServerState> joinServerWithCode(String server, String code, String deviceName);

  // Forgot password: the server emails a reset link; it answers alike whether the address
  // has an account.
  Future<void> signInByEmail(String server, String email);

  Future<List<ServerPerson>> serverPeople();

  Future<PersonInvite> invitePerson(String name, String email);

  Future<PersonInvite> reinvitePerson(String user);

  Future<void> promotePerson(String user);

  Future<void> removePerson(String user);

  Future<PeerList> peers();

  Future<Peer> addPeer(String name, String email, {String? githubLogin});

  // An empty `githubLogin` clears it.
  Future<Peer> editPeer(String id, {String? name, String? email, String? githubLogin});

  Future<void> removePeer(String id);
}

class RustPeopleCalls implements PeopleCalls {
  RustPeopleCalls(this._app);

  final CortexApp _app;

  @override
  JoinLink? takeJoinLink() => _app.takeJoinLink();

  @override
  JoinLink readJoinLink(String text) => _app.readJoinLink(text: text);

  @override
  void joinLinkArrived(String text) => _app.joinLinkArrived(text: text);

  @override
  Future<ServerState> joinServer(String server, String code, String password, String deviceName) =>
      _app.joinServer(server: server, code: code, password: password, deviceName: deviceName);

  @override
  Future<ServerState> joinServerWithCode(String server, String code, String deviceName) =>
      _app.joinServerWithCode(server: server, code: code, deviceName: deviceName);

  @override
  Future<void> signInByEmail(String server, String email) =>
      _app.signInByEmail(server: server, email: email);

  @override
  Future<List<ServerPerson>> serverPeople() => _app.serverPeople();

  @override
  Future<PersonInvite> invitePerson(String name, String email) =>
      _app.invitePerson(name: name, email: email);

  @override
  Future<PersonInvite> reinvitePerson(String user) => _app.reinvitePerson(user: user);

  @override
  Future<void> promotePerson(String user) => _app.promotePerson(user: user);

  @override
  Future<void> removePerson(String user) => _app.removePerson(user: user);

  @override
  Future<PeerList> peers() => _app.peers();

  @override
  Future<Peer> addPeer(String name, String email, {String? githubLogin}) =>
      _app.addPeer(name: name, email: email, githubLogin: githubLogin);

  @override
  Future<Peer> editPeer(String id, {String? name, String? email, String? githubLogin}) =>
      _app.editPeer(id: id, name: name, email: email, githubLogin: githubLogin);

  @override
  Future<void> removePeer(String id) => _app.removePeer(id: id);
}
