// Tool paths on a side seen through a guest's lens (docs/06 §10, Agents): a guest path maps
// to the owner's only when the guest can see what is there, so hidden and missing answer
// alike, and only pages at Can edit take writes.
use vault_core::{RevHash, Vault, VaultError, VaultPath};

use crate::host::{GuestLens, Side};
use crate::reply::{ToolError, ToolResult};

impl GuestLens<'_> {
    // The owner's path for guest path `guest`.
    pub(crate) fn owner(&self, guest: &VaultPath) -> ToolResult<VaultPath> {
        let hidden = || ToolError::Vault(VaultError::NotFound(guest.as_str().to_owned()));
        let owner = self
            .projection
            .owner_path(guest.as_str())
            .ok_or_else(hidden)?;
        VaultPath::parse(&owner).map_err(|_| hidden())
    }

    // The owner's path for guest note `guest`, when the guest may edit there.
    pub(crate) fn editable(&self, side: &Side, guest: &VaultPath) -> ToolResult<VaultPath> {
        let owner = self.owner(guest)?;
        self.may_write(side, guest.as_str(), owner.as_str())?;
        Ok(owner)
    }

    // The owner's path for guest note `guest`, when the guest may comment there.
    pub(crate) fn commentable(&self, side: &Side, guest: &VaultPath) -> ToolResult<VaultPath> {
        let owner = self.owner(guest)?;
        match owner.is_note() && (self.may_comment)(owner.as_str()) {
            true => Ok(owner),
            false => Err(ToolError::ReadOnlySide(side.name(guest.as_str()))),
        }
    }

    // The owner's slug for a page to create at guest slug `guest` (no `.md`), when the
    // guest may edit there.
    pub(crate) fn new_page(&self, side: &Side, guest: &str) -> ToolResult<String> {
        let page = format!("{guest}.md");
        let scope = self.projection.scope;
        let owner = scope.to_owner(&page).ok_or_else(|| {
            ToolError::Invalid(format!(
                "{} is outside the shared page; name a path under {}/",
                side.name(guest),
                side.name(scope.stem()),
            ))
        })?;
        self.may_write(side, &page, &owner)?;
        Ok(owner.trim_end_matches(".md").to_owned())
    }

    // The owner's rev of note `owner`, while guest note `guest` is still at the projected
    // rev `expected`.
    pub(crate) fn current_rev(
        &self,
        vault: &Vault,
        guest: &VaultPath,
        owner: &VaultPath,
        expected: &RevHash,
    ) -> ToolResult<RevHash> {
        let shown = guest.as_str();
        let current = vault
            .guest_rev(owner, &self.projection)
            .map_err(|error| error.naming(shown))?;
        if &current != expected {
            let path = shown.to_owned();
            return Err(ToolError::Vault(VaultError::StaleRev { path, current }));
        }
        let (_, rev) = vault.read(owner).map_err(|error| error.naming(shown))?;
        Ok(rev)
    }

    // The guest's path for owner path `owner`, which the guest can see.
    pub(crate) fn guest(&self, owner: &str) -> String {
        self.projection.guest_path(owner).unwrap_or_default()
    }

    fn may_write(&self, side: &Side, guest: &str, owner: &str) -> ToolResult<()> {
        match owner.ends_with(".md") && (self.may_edit)(owner) {
            true => Ok(()),
            false => Err(ToolError::ReadOnlySide(side.name(guest))),
        }
    }
}
