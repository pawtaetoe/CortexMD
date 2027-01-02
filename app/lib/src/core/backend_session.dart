part of 'backend.dart';

// The session: the open vault, the vaults on this device, and app-core's events.
abstract interface class SessionBackend {
  // The open vault: its folder, which keys what is kept per vault, whether it is read-only,
  // and what its notices say. Its renames are told once.
  Future<VaultFacts> vaultFacts();

  // The vault folders opened on this device, most recent first (docs/03 §5).
  Future<List<KnownVault>> listVaults();

  // Checks a picked folder, kept for `openChosenVault`.
  Future<FolderChoice> checkVaultFolder(String folder);

  // Each switches the open vault; the window starts over after.
  Future<void> openChosenVault();

  Future<void> openKnownVault(String root);

  // Tries again the saved folder that couldn't open at launch.
  Future<void> reopenVault();

  Future<void> forgetVault(String root);

  // Opens a github.com page in the browser; a phone throws code UNSUPPORTED.
  Future<void> openGitHubLink(String url);

  // Opens a web or mail link in the system's own app for it; a phone throws code UNSUPPORTED.
  Future<void> openWebLink(String url);

  // app-core's events (`vault-changed`, `sync-status`, ...), listened to once.
  Stream<AppEvent> get events;

  // Coming back to the window catches up with the server and GitHub.
  void foreground();
}

mixin _RustSession implements Backend {
  CortexApp get _app;

  @override
  Future<VaultFacts> vaultFacts() => _app.vaultFacts();

  @override
  Future<List<KnownVault>> listVaults() => _app.listVaults();

  @override
  Future<FolderChoice> checkVaultFolder(String folder) => _app.checkVaultFolder(folder: folder);

  @override
  Future<void> openChosenVault() => _app.openChosenVault();

  @override
  Future<void> openKnownVault(String root) => _app.openKnownVault(root: root);

  @override
  Future<void> reopenVault() => _app.reopenVault();

  @override
  Future<void> forgetVault(String root) => _app.forgetVault(root: root);

  @override
  Future<void> openGitHubLink(String url) => _app.openGithubLink(url: url);

  @override
  Future<void> openWebLink(String url) => _app.openWebLink(url: url);

  @override
  Stream<AppEvent> get events => _app.events();

  @override
  void foreground() => _app.foreground();
}
