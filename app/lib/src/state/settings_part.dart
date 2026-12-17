// Where Settings opens when something sends the user there to fix a problem, so it is one
// tap and not a hunt.
enum SettingsPart {
  // The Server section as it is.
  server,
  // The Server section with the sign-in form open for this account, its password to type.
  signIn,
  // About, where the update is.
  updates,
}
