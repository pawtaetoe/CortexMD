// Collaborators and pending invitations (docs/04 §5).

use serde::{Deserialize, Serialize};
use serde_json::json;
use vault_core::RepoName;

use super::{Admin, AdminResult, PAGE_SIZE, REPO_SCOPE, segment};
use crate::api::Method;
use crate::remote::Login;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Read,
    Triage,
    Write,
    Maintain,
    Admin,
}

impl Role {
    // The name the collaborators endpoint takes.
    fn permission(self) -> &'static str {
        match self {
            Self::Read => "pull",
            Self::Triage => "triage",
            Self::Write => "push",
            Self::Maintain => "maintain",
            Self::Admin => "admin",
        }
    }
}

// `role` as GitHub names it, which may be an organisation's custom role.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Collaborator {
    pub login: String,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    pub id: u64,
    pub login: Option<String>,
    pub role: String,
    pub created_at: String,
}

#[derive(Deserialize)]
struct RestCollaborator {
    login: String,
    role_name: String,
}

#[derive(Deserialize)]
struct RestInvitation {
    id: u64,
    invitee: Option<Login>,
    permissions: String,
    created_at: String,
}

impl Admin<'_> {
    // People added to the repository itself, not reaching it through an organisation.
    pub fn collaborators(&self, repo: &RepoName) -> AdminResult<Vec<Collaborator>> {
        let path = format!("/repos/{repo}/collaborators?affiliation=direct");
        let listed: Vec<RestCollaborator> = self.list(repo, REPO_SCOPE, &path, None, PAGE_SIZE)?;
        Ok(listed
            .into_iter()
            .map(|person| Collaborator {
                login: person.login,
                role: person.role_name,
            })
            .collect())
    }

    pub fn invitations(&self, repo: &RepoName) -> AdminResult<Vec<Invitation>> {
        let path = format!("/repos/{repo}/invitations");
        let listed: Vec<RestInvitation> = self.list(repo, REPO_SCOPE, &path, None, PAGE_SIZE)?;
        Ok(listed
            .into_iter()
            .map(|invite| Invitation {
                id: invite.id,
                login: invite.invitee.map(|user| user.login),
                role: invite.permissions,
                created_at: invite.created_at,
            })
            .collect())
    }

    // Invites `login`; GitHub gives an existing collaborator the role instead.
    pub fn invite(&self, repo: &RepoName, login: &str, role: Role) -> AdminResult<()> {
        let path = format!("/repos/{repo}/collaborators/{}", segment(login)?);
        self.act_with(
            repo,
            Method::Put,
            path,
            json!({ "permission": role.permission() }),
        )?;
        Ok(())
    }

    pub fn set_role(&self, repo: &RepoName, login: &str, role: Role) -> AdminResult<()> {
        self.invite(repo, login, role)
    }

    pub fn remove_collaborator(&self, repo: &RepoName, login: &str) -> AdminResult<()> {
        let path = format!("/repos/{repo}/collaborators/{}", segment(login)?);
        self.act(repo, Method::Delete, path)?;
        Ok(())
    }

    pub fn cancel_invitation(&self, repo: &RepoName, id: u64) -> AdminResult<()> {
        self.act(
            repo,
            Method::Delete,
            format!("/repos/{repo}/invitations/{id}"),
        )?;
        Ok(())
    }
}
