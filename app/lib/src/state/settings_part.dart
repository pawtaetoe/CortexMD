// The pages of Settings, in the order its list shows them.
enum SettingsPage {
  account,
  // Under Account.
  server,
  devices,
  people,
  look,
  writing,
  import,
  about,
  agents,
  // Under Agents.
  localAgents,
  agentTokens,
  github;

  // The page this one opens from; null for one in the list.
  SettingsPage? get parent => switch (this) {
    server => account,
    localAgents || agentTokens => agents,
    _ => null,
  };

  // The page of the list this one belongs to.
  SettingsPage get listed => parent ?? this;
}

// Where Settings opens when something sends the user there to fix a problem, so it is one
// tap and not a hunt.
enum SettingsPart {
  // The server as it is.
  server(SettingsPage.server),
  // The sign-in form open for this account, its password to type.
  signIn(SettingsPage.server),
  // Where the update is.
  updates(SettingsPage.about),
  // Where a GitHub token goes.
  github(SettingsPage.github);

  const SettingsPart(this.page);

  final SettingsPage page;
}
