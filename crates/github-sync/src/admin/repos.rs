// The repositories the admin token may manage, for the admin tab's picker.

use super::{Admin, AdminError, AdminResult, REPO_SCOPE};
use crate::repos::{AvailableRepo, user_repos};

impl Admin<'_> {
    // Where the token's user has admin rights, newest pushed first; at most 500.
    pub fn repos(&self) -> AdminResult<Vec<AvailableRepo>> {
        user_repos(&self.remote, |repo| repo.permissions.admin)
            .map(|found| found.repos)
            .map_err(|error| AdminError::from_api(error, self.remote.refusal(), None, REPO_SCOPE))
    }
}
