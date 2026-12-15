// Settings → GitHub kept on the device, in the app's data folder (docs/04 §2–§4): the
// repositories linked to Local, the ones agents may write to, and the read-only lock's
// overrides with the token's login. Never the token, which only the credential store holds.

use std::io;
use std::path::Path;

use github_sync::RepoName;
use serde::{Deserialize, Serialize};

use crate::vault_place::write_data;

const SETTINGS_FILE: &str = "github.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubSettings {
    // Local's links; spaces' links live on the server.
    pub local_repos: Vec<RepoName>,
    // The agent allowlist (docs/04 §4, Guardrails).
    pub agent_repos: Vec<RepoName>,
    // The work token's GitHub login; None until GitHub has said, which keeps every repository
    // read-only.
    pub login: Option<String>,
    // Repositories switched to "Always editable".
    pub always_editable: Vec<RepoName>,
    // Owned repositories switched back to read-only.
    pub always_locked: Vec<RepoName>,
}

// The settings as saved before Local held links: `repos` was the whole mirror set. Files from
// before the lock have no login and no overrides.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    repos: Option<Vec<RepoName>>,
    local_repos: Option<Vec<RepoName>>,
    #[serde(default)]
    agent_repos: Vec<RepoName>,
    #[serde(default)]
    login: Option<String>,
    #[serde(default)]
    always_editable: Vec<RepoName>,
    #[serde(default)]
    always_locked: Vec<RepoName>,
}

impl GitHubSettings {
    // The saved settings; none if none were saved or the file is unreadable. Older settings'
    // `repos` become Local's links, once.
    pub fn load(data_dir: &Path) -> Self {
        let text = match std::fs::read_to_string(data_dir.join(SETTINGS_FILE)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(error) => {
                eprintln!("Couldn't read the GitHub settings, so none apply: {error}");
                return Self::default();
            }
        };
        let Ok(saved) = serde_json::from_str::<Saved>(&text) else {
            eprintln!("The GitHub settings are damaged, so none apply.");
            return Self::default();
        };
        let upgrading = saved.local_repos.is_none() && saved.repos.is_some();
        let settings = Self {
            local_repos: saved.local_repos.or(saved.repos).unwrap_or_default(),
            agent_repos: saved.agent_repos,
            login: saved.login,
            always_editable: saved.always_editable,
            always_locked: saved.always_locked,
        };
        if upgrading && let Err(error) = settings.save(data_dir) {
            eprintln!("Couldn't save the GitHub settings' Local repositories: {error}");
        }
        settings
    }

    pub fn save(&self, data_dir: &Path) -> io::Result<()> {
        let text = serde_json::to_string(self).map_err(io::Error::other)?;
        write_data(data_dir, SETTINGS_FILE, &text)
    }

    // Whether the token's user owns `repo`; never while the login is unknown.
    pub fn owns(&self, repo: &RepoName) -> bool {
        self.login
            .as_deref()
            .is_some_and(|login| login.eq_ignore_ascii_case(repo.owner()))
    }

    // Settings' "Always editable" switch. Off, an owned repository is kept read-only, and
    // anyone else's falls back to read-only by default.
    pub fn set_always_editable(&mut self, repo: &RepoName, on: bool) {
        self.always_editable.retain(|kept| kept != repo);
        self.always_locked.retain(|kept| kept != repo);
        if on {
            self.always_editable.push(repo.clone());
        } else if self.owns(repo) {
            self.always_locked.push(repo.clone());
        }
    }
}

// `typed` as repository names, each once in the order given; the first that isn't
// `owner/name` is refused, named.
pub fn parse_repos(typed: &[String]) -> Result<Vec<RepoName>, String> {
    let mut repos: Vec<RepoName> = Vec::new();
    for text in typed {
        let text = text.trim();
        let repo = RepoName::parse(text).ok_or_else(|| text.to_owned())?;
        if !repos.contains(&repo) {
            repos.push(repo);
        }
    }
    Ok(repos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_restart_and_damage() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(GitHubSettings::load(dir.path()), GitHubSettings::default());
        let settings = GitHubSettings {
            local_repos: parse_repos(&["o/r".to_owned()]).unwrap(),
            agent_repos: Vec::new(),
            login: Some("ada".to_owned()),
            always_editable: parse_repos(&["team/site".to_owned()]).unwrap(),
            always_locked: parse_repos(&["ada/notes".to_owned()]).unwrap(),
        };
        settings.save(dir.path()).unwrap();
        assert_eq!(GitHubSettings::load(dir.path()), settings);
        std::fs::write(dir.path().join(SETTINGS_FILE), "{\"repos\":").unwrap();
        assert_eq!(GitHubSettings::load(dir.path()), GitHubSettings::default());
    }

    #[test]
    fn older_repos_become_local_links_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(SETTINGS_FILE);
        std::fs::write(&file, r#"{"repos":["o/r"],"agentRepos":["o/r"]}"#).unwrap();
        let upgraded = GitHubSettings::load(dir.path());
        let names: Vec<&str> = upgraded.local_repos.iter().map(RepoName::as_str).collect();
        assert_eq!(names, ["o/r"]);
        assert_eq!(upgraded.agent_repos, upgraded.local_repos);
        let saved = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            saved,
            r#"{"localRepos":["o/r"],"agentRepos":["o/r"],"login":null,"alwaysEditable":[],"alwaysLocked":[]}"#
        );
        // An older file has no login, so nothing starts editable.
        assert_eq!(upgraded.login, None);
        assert!(!upgraded.owns(&upgraded.local_repos[0]));

        // Unlinking everything afterwards stays unlinked.
        let emptied = GitHubSettings {
            local_repos: Vec::new(),
            ..upgraded
        };
        emptied.save(dir.path()).unwrap();
        assert_eq!(GitHubSettings::load(dir.path()), emptied);
    }

    #[test]
    fn an_empty_local_list_stays_empty_beside_older_repos() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(SETTINGS_FILE);
        let text = r#"{"repos":["o/r"],"localRepos":[],"agentRepos":[]}"#;
        std::fs::write(&file, text).unwrap();
        assert_eq!(GitHubSettings::load(dir.path()), GitHubSettings::default());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }

    #[test]
    fn a_file_from_before_the_lock_loads_with_no_overrides_and_is_left_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(SETTINGS_FILE);
        let text = r#"{"localRepos":["o/r"],"agentRepos":["o/r"]}"#;
        std::fs::write(&file, text).unwrap();
        let loaded = GitHubSettings::load(dir.path());
        assert_eq!(loaded.login, None);
        assert!(loaded.always_editable.is_empty() && loaded.always_locked.is_empty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }

    #[test]
    fn switching_always_editable_off_keeps_only_owned_repositories_locked() {
        let repo = |name: &str| RepoName::parse(name).unwrap();
        let mut settings = GitHubSettings {
            login: Some("Ada".to_owned()),
            ..GitHubSettings::default()
        };
        settings.set_always_editable(&repo("team/site"), true);
        settings.set_always_editable(&repo("ada/notes"), true);
        assert_eq!(
            settings.always_editable,
            [repo("team/site"), repo("ada/notes")]
        );

        settings.set_always_editable(&repo("team/site"), false);
        settings.set_always_editable(&repo("ada/notes"), false);
        assert!(settings.always_editable.is_empty());
        assert_eq!(settings.always_locked, [repo("ada/notes")]);

        settings.set_always_editable(&repo("ada/notes"), true);
        assert_eq!(settings.always_editable, [repo("ada/notes")]);
        assert!(settings.always_locked.is_empty());
    }

    #[test]
    fn repos_are_kept_once_and_a_bad_name_is_refused() {
        let typed = [" o/r ".to_owned(), "O/R".to_owned(), "o/other".to_owned()];
        let repos = parse_repos(&typed).unwrap();
        let names: Vec<&str> = repos.iter().map(RepoName::as_str).collect();
        assert_eq!(names, ["o/r", "o/other"]);
        assert_eq!(parse_repos(&["o r".to_owned()]), Err("o r".to_owned()));
        assert!(parse_repos(&[]).unwrap().is_empty());
    }
}
