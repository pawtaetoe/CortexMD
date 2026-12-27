// The server's list of spaces and share roots, the record of it kept in the app's data
// folder (`spaces.json`), and where each root in that record opens.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::server_link::is_personal;
use crate::sides::{Side, valid_root_slug};
use crate::spaces::{
    AGENT_ACCESS, AGENTS_NONE, DEFAULT_AGENTS, LEVELS, SharedPage, SharedRoot, Space,
};

pub const RECORD_FILE: &str = "spaces.json";
// A space's vault id on the server, and its folder here, is `s-<slug>`.
const SPACE_FOLDER_PREFIX: &str = "s-";
// A share root's vault id, and its folder here, is `p-<page_id>`, the id 12 hex digits.
const SHARE_FOLDER_PREFIX: &str = "p-";
const PAGE_ID_LEN: usize = 12;
// A share root's orphaned files go under `orphaned/shared/<root-slug>/`.
const SHARED_ORPHANS: &str = "shared";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptSpace {
    pub vault_id: String,
    #[serde(flatten)]
    pub space: Space,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptShared {
    pub vault_id: String,
    pub agents: String,
    #[serde(flatten)]
    pub root: SharedRoot,
}

impl KeptShared {
    pub fn for_agents(&self) -> Option<bool> {
        (self.agents != AGENTS_NONE).then(|| self.root.writable() && self.agents == DEFAULT_AGENTS)
    }
}

// Where and how a root of either kind opens, syncs and is removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootPlace {
    pub side: Side,
    pub vault_id: String,
    // Its folder's name under `server-vaults/`.
    pub folder: String,
    pub writable: bool,
    pub name: String,
    // The folder under `orphaned/` its unsynced edits go to.
    pub orphaned_as: String,
}

impl KeptSpace {
    fn place(&self) -> RootPlace {
        let slug = &self.space.slug;
        RootPlace {
            side: Side::Space(slug.clone()),
            vault_id: self.vault_id.clone(),
            folder: format!("{SPACE_FOLDER_PREFIX}{slug}"),
            writable: self.space.writable(),
            name: self.space.name.clone(),
            orphaned_as: slug.clone(),
        }
    }
}

impl KeptShared {
    // Its folder is named by the page's id, which, unlike its slug, never changes.
    fn place(&self) -> RootPlace {
        let slug = &self.root.slug;
        RootPlace {
            side: Side::Shared(slug.clone()),
            vault_id: self.vault_id.clone(),
            folder: self.vault_id.clone(),
            writable: self.root.writable(),
            name: self.root.title.clone(),
            orphaned_as: format!("{SHARED_ORPHANS}/{slug}"),
        }
    }
}

// The last known spaces and share roots, with the server and user they belong to, so a
// folder is never synced with another server's root of the same name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceRecord {
    pub url: String,
    pub user: String,
    pub spaces: Vec<KeptSpace>,
    // Absent from records kept before pages could be shared.
    #[serde(default)]
    pub shared: Vec<KeptShared>,
    // The user's own shared pages, for their badges offline too.
    #[serde(default)]
    pub pages: Vec<SharedPage>,
    // The server's marker of the list these roots are from. A server that doesn't know it was
    // restored to a time before that list. None from one without markers.
    #[serde(default)]
    pub marker: Option<String>,
    // The vault ids of the roots kept here though the server no longer lists them.
    #[serde(default)]
    pub gone: Vec<String>,
}

impl SpaceRecord {
    pub fn load(data_dir: &Path) -> Self {
        match fs::read_to_string(data_dir.join(RECORD_FILE)) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                eprintln!("The list of spaces is damaged, so it is asked for again.");
                Self::default()
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                eprintln!("Couldn't read the list of spaces, so it is asked for again: {error}");
                Self::default()
            }
        }
    }

    pub fn belongs_to(&self, url: &str, user: &str) -> bool {
        self.url == url && self.user == user
    }

    pub fn find(&self, slug: &str) -> Option<&KeptSpace> {
        self.spaces.iter().find(|kept| kept.space.slug == slug)
    }

    // The roots of this record that `next` no longer has.
    pub fn not_in(&self, next: &Self) -> Self {
        let there = next.places();
        let mut gone = self.clone();
        let is_gone = |vault_id: &str| there.iter().all(|place| place.vault_id != vault_id);
        gone.spaces.retain(|kept| is_gone(&kept.vault_id));
        gone.shared.retain(|kept| is_gone(&kept.vault_id));
        gone
    }

    // Keeps the roots `gone` of the older record `before` in this one. The marker stays the older
    // one, so the next list is compared with the time they were still there.
    pub fn keep_gone(&mut self, before: &Self, gone: Self) {
        self.marker.clone_from(&before.marker);
        self.gone = gone
            .places()
            .into_iter()
            .map(|place| place.vault_id)
            .collect();
        self.spaces.extend(gone.spaces);
        self.shared.extend(gone.shared);
    }

    // Drops the root with `vault_id`.
    pub fn drop_root(&mut self, vault_id: &str) {
        self.spaces.retain(|kept| kept.vault_id != vault_id);
        self.shared.retain(|kept| kept.vault_id != vault_id);
        self.gone.retain(|gone| gone != vault_id);
    }

    pub fn place(&self, side: &Side) -> Option<RootPlace> {
        self.places().into_iter().find(|place| place.side == *side)
    }

    // Every root, spaces first.
    pub fn places(&self) -> Vec<RootPlace> {
        let spaces = self.spaces.iter().map(KeptSpace::place);
        spaces
            .chain(self.shared.iter().map(KeptShared::place))
            .collect()
    }
}

// Whether `vault_id` can name a share root's folder: `p-` and 12 lower-case hex digits.
fn valid_share_vault(vault_id: &str) -> bool {
    vault_id
        .strip_prefix(SHARE_FOLDER_PREFIX)
        .is_some_and(|id| {
            id.len() == PAGE_ID_LEN
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
}

// `GET /api/v1/vaults`, as far as spaces and share roots need it. `agent_access`, `members`
// and `sharer` are read when the server sends them.
#[derive(Deserialize)]
pub struct Listed {
    pub vaults: Vec<ListedVault>,
    pub marker: Option<String>,
    // Whether the server knows the marker it was asked about, so a root it no longer lists was
    // taken away rather than lost. Older servers don't say.
    #[serde(default)]
    pub marker_known: bool,
}

#[derive(Deserialize)]
pub struct ListedVault {
    pub vault_id: String,
    pub role: String,
    pub kind: Option<String>,
    pub name: Option<String>,
    pub slug: Option<String>,
    #[serde(default)]
    pub archived: bool,
    pub agent_access: Option<String>,
    pub members: Option<u32>,
    sharer: Option<String>,
    // A space's linked repositories; none from a server without links.
    #[serde(default)]
    pub repos: Vec<String>,
}

impl ListedVault {
    pub fn is_personal(&self) -> bool {
        is_personal(self.kind.as_deref(), &self.role)
    }

    // As a kept share root, if it is one this build can name and keep apart.
    pub fn shared(self) -> Option<KeptShared> {
        if self.kind.as_deref() != Some("shared") || !valid_share_vault(&self.vault_id) {
            return None;
        }
        let slug = self.slug.filter(|slug| valid_root_slug(slug))?;
        // A level this build doesn't know only views.
        let level = match LEVELS.contains(&self.role.as_str()) {
            true => self.role,
            false => LEVELS[0].to_owned(),
        };
        let agents = self
            .agent_access
            .filter(|agents| AGENT_ACCESS.contains(&agents.as_str()))
            .unwrap_or_else(|| DEFAULT_AGENTS.to_owned());
        Some(KeptShared {
            vault_id: self.vault_id,
            agents,
            root: SharedRoot {
                title: self.name.unwrap_or_else(|| slug.clone()),
                slug,
                sharer: self.sharer.unwrap_or_default(),
                level,
            },
        })
    }
}
