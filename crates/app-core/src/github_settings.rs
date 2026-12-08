// Settings → GitHub kept on the device, in the app's data folder (docs/04 §2–§4): the
// repositories to mirror and the ones agents may write to. Never the token, which only the
// credential store holds.

use std::io;
use std::path::Path;

use github_sync::RepoName;
use serde::{Deserialize, Serialize};

use crate::vault_place::write_data;

const SETTINGS_FILE: &str = "github.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubSettings {
    #[serde(default)]
    pub repos: Vec<RepoName>,
    // The agent allowlist (docs/04 §4, Guardrails).
    #[serde(default)]
    pub agent_repos: Vec<RepoName>,
}

impl GitHubSettings {
    // The saved settings; none if none were saved or the file is unreadable.
    pub fn load(data_dir: &Path) -> Self {
        let text = match std::fs::read_to_string(data_dir.join(SETTINGS_FILE)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(error) => {
                eprintln!("Couldn't read the GitHub settings, so none apply: {error}");
                return Self::default();
            }
        };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            eprintln!("The GitHub settings are damaged, so none apply.");
            Self::default()
        })
    }

    pub fn save(&self, data_dir: &Path) -> io::Result<()> {
        let text = serde_json::to_string(self).map_err(io::Error::other)?;
        write_data(data_dir, SETTINGS_FILE, &text)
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
            repos: parse_repos(&["o/r".to_owned()]).unwrap(),
            agent_repos: Vec::new(),
        };
        settings.save(dir.path()).unwrap();
        assert_eq!(GitHubSettings::load(dir.path()), settings);
        std::fs::write(dir.path().join(SETTINGS_FILE), "{\"repos\":").unwrap();
        assert_eq!(GitHubSettings::load(dir.path()), GitHubSettings::default());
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
