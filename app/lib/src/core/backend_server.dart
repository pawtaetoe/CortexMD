part of 'backend.dart';

// The server: sign-in, sync, the account, devices, agent tokens and agent access.
abstract interface class ServerBackend {
  Future<ServerState> serverState();

  Future<ServerState> setServer({required bool enabled, String? url});

  // The answer when a sign-in or new address came back with `leftEdits`: `goOn` makes the
  // change, else it is dropped.
  Future<ServerState> leaveEdits({required bool goOn});

  // The user's answer about the `count` files a `held-removals` event said wait on `side`:
  // `keep` puts them back on the server, else they are removed here.
  Future<void> answerRemovals({required String side, required int count, required bool keep});

  // Whether the server at `url` still needs its first admin, so Settings offers to create one.
  Future<bool> serverNeedsAdmin(String url);

  // Signs this device in at `url`; a wrong email or password changes nothing.
  Future<ServerState> signInToServer({
    required String url,
    required String email,
    required String password,
    required String deviceName,
  });

  // Makes the first admin of the empty server at `url` and signs this device in as them.
  Future<ServerState> createServerAdmin({
    required String url,
    required String name,
    required String email,
    required String password,
    required String deviceName,
  });

  // What the Server side's sync is doing; later changes come as `sync-status` events.
  Future<SyncStatus> syncStatus();

  Future<Account> account();

  // Sets the name others see; the account after.
  Future<Account> renameAccount(String name);

  Future<List<DeviceEntry>> devices();

  // A one-time code, and its link, that signs another of the user's devices in.
  Future<NewDeviceCode> addDevice();

  // Revoking this device signs out here; the server settings after, else null.
  Future<ServerState?> revokeDevice(String deviceId);

  Future<List<AgentTokenEntry>> agentTokens();

  Future<NewAgentToken> createAgentToken(String name);

  Future<void> revokeAgentToken(String id);

  String get appVersion;

  // Agent access (docs/02 §6): the local MCP endpoint agents on this device use.
  Future<AgentAccess> agentAccess();

  Future<AgentAccess> setAgentAccess(bool enabled);

  Future<AgentAccess> setAgentPort(int port);

  Future<AgentAccess> newAgentToken();

  Future<String> agentMcpConfig();

  // Gives Claude Code the signed-in server with a new agent token named for this device.
  Future<ClaudeConnected> connectClaudeCode(String deviceName);
}

mixin _RustServer implements Backend {
  CortexApp get _app;

  @override
  Future<ServerState> serverState() => _app.serverState();

  @override
  Future<SyncStatus> syncStatus() => _app.syncStatus();

  @override
  Future<ServerState> setServer({required bool enabled, String? url}) =>
      _app.setServer(enabled: enabled, url: url);

  @override
  Future<ServerState> leaveEdits({required bool goOn}) => _app.leaveEdits(goOn: goOn);

  @override
  Future<void> answerRemovals({required String side, required int count, required bool keep}) =>
      _app.answerRemovals(side: side, count: count, keep: keep);

  @override
  Future<bool> serverNeedsAdmin(String url) => _app.serverNeedsAdmin(server: url);

  @override
  Future<ServerState> signInToServer({
    required String url,
    required String email,
    required String password,
    required String deviceName,
  }) => _app.signInToServer(server: url, email: email, password: password, deviceName: deviceName);

  @override
  Future<ServerState> createServerAdmin({
    required String url,
    required String name,
    required String email,
    required String password,
    required String deviceName,
  }) => _app.createServerAdmin(
    server: url,
    name: name,
    email: email,
    password: password,
    deviceName: deviceName,
  );

  @override
  Future<Account> account() => _app.account();

  @override
  Future<Account> renameAccount(String name) => _app.renameAccount(name: name);

  @override
  Future<List<DeviceEntry>> devices() => _app.devices();

  @override
  Future<NewDeviceCode> addDevice() => _app.addDevice();

  @override
  Future<ServerState?> revokeDevice(String deviceId) => _app.revokeDevice(deviceId: deviceId);

  @override
  Future<List<AgentTokenEntry>> agentTokens() => _app.agentTokens();

  @override
  Future<NewAgentToken> createAgentToken(String name) => _app.createAgentToken(name: name);

  @override
  Future<void> revokeAgentToken(String id) => _app.revokeAgentToken(id: id);

  @override
  String get appVersion => _app.appVersion();

  @override
  Future<AgentAccess> agentAccess() => _app.agentAccess();

  @override
  Future<AgentAccess> setAgentAccess(bool enabled) => _app.setAgentAccess(enabled: enabled);

  @override
  Future<AgentAccess> setAgentPort(int port) => _app.setAgentPort(port: port);

  @override
  Future<AgentAccess> newAgentToken() => _app.newAgentToken();

  @override
  Future<String> agentMcpConfig() => _app.agentMcpConfig();

  @override
  Future<ClaudeConnected> connectClaudeCode(String deviceName) =>
      _app.connectClaudeCode(deviceName: deviceName);
}
