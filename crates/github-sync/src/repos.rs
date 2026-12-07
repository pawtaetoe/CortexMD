// The repositories a token reaches, for Settings' picker (docs/04 §3): read straight from
// GitHub, never mirrored.

use serde::{Deserialize, Serialize};
use vault_core::RepoName;

use crate::api::GitHubApi;
use crate::error::Result;
use crate::remote::Remote;

// GitHub's largest page.
const PAGE_SIZE: usize = 100;
// Pages read at most; the rest can still be typed as owner/name.
const MAX_PAGES: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AvailableRepo {
    pub name: RepoName,
    pub private: bool,
    pub description: Option<String>,
}

// - `repos`: newest pushed first; archived ones left out, as their issues can't change.
// - `more`: the token reaches more than were read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AvailableRepos {
    pub repos: Vec<AvailableRepo>,
    pub more: bool,
}

#[derive(Deserialize)]
struct RestRepo {
    full_name: String,
    #[serde(default)]
    private: bool,
    description: Option<String>,
    #[serde(default)]
    archived: bool,
}

// Every repository the token's user owns, collaborates on or reaches through an organisation.
pub fn available_repos(api: &dyn GitHubApi, now: i64) -> Result<AvailableRepos> {
    let remote = Remote::new(api, now, None);
    let mut repos = Vec::new();
    for page in 1..=MAX_PAGES {
        let path = format!(
            "/user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page={PAGE_SIZE}&page={page}",
        );
        let listed: Vec<RestRepo> = remote.get(path)?;
        let full = listed.len() == PAGE_SIZE;
        repos.extend(
            listed
                .into_iter()
                .filter(|repo| !repo.archived)
                .filter_map(|repo| {
                    Some(AvailableRepo {
                        name: RepoName::parse(&repo.full_name)?,
                        private: repo.private,
                        description: repo.description.filter(|text| !text.trim().is_empty()),
                    })
                }),
        );
        if !full {
            return Ok(AvailableRepos { repos, more: false });
        }
    }
    Ok(AvailableRepos { repos, more: true })
}
