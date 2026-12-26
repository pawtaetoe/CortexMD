// Agent tokens over `server.db`: making, listing, revoking and authenticating them.

use rusqlite::Transaction;

use crate::db::agent_tokens::{self, AgentTokenRow};
use crate::db::users;
use crate::domain::devices::signed_in;
use crate::domain::directory::{
    AgentSession, DeviceSession, Directory, DirectoryError, DirectoryResult, NewAgentToken, label,
};
use crate::domain::secrets::{IssuedToken, PresentedToken, TokenKind};

impl Directory {
    // Makes an agent token for `user`, as the admin does from the CLI.
    pub fn create_agent_token(&self, user: &str, name: &str) -> DirectoryResult<NewAgentToken> {
        self.db().in_transaction(|tx| {
            let user = users::by_name(tx, user)?
                .ok_or_else(|| DirectoryError::UnknownUser(user.to_owned()))?;
            issue_agent_token(tx, user.id, name)
        })
    }

    // Makes an agent token for `session`'s user while its device is signed in, as signing
    // everything out ends only the tokens there are.
    pub fn create_own_agent_token(
        &self,
        session: &DeviceSession,
        name: &str,
    ) -> DirectoryResult<NewAgentToken> {
        self.db().in_transaction(|tx| {
            signed_in(tx, session)?;
            issue_agent_token(tx, session.user.id, name)
        })
    }

    // `user`'s agent tokens, revoked ones too.
    pub fn agent_tokens(&self, user: &str) -> DirectoryResult<Vec<AgentTokenRow>> {
        let db = self.db();
        let user = users::by_name(db.conn(), user)?
            .ok_or_else(|| DirectoryError::UnknownUser(user.to_owned()))?;
        Ok(agent_tokens::of_user(db.conn(), user.id, true)?)
    }

    // `user_id`'s live agent tokens.
    pub fn live_agent_tokens(&self, user_id: i64) -> DirectoryResult<Vec<AgentTokenRow>> {
        Ok(agent_tokens::of_user(self.db().conn(), user_id, false)?)
    }

    pub fn revoke_agent_token(&self, id: &str) -> DirectoryResult<()> {
        self.revoke_agent_token_of(id, None)
    }

    // Revokes agent token `id` only if it is one of `user_id`'s.
    pub fn revoke_own_agent_token(&self, user_id: i64, id: &str) -> DirectoryResult<()> {
        self.revoke_agent_token_of(id, Some(user_id))
    }

    fn revoke_agent_token_of(&self, id: &str, user_id: Option<i64>) -> DirectoryResult<()> {
        if agent_tokens::revoke(self.db().conn(), id, user_id)? {
            Ok(())
        } else {
            Err(DirectoryError::UnknownToken(id.to_owned()))
        }
    }

    // The live agent token's user, or `None` for any token that isn't one.
    pub fn authenticate_agent(&self, token: &str) -> DirectoryResult<Option<AgentSession>> {
        let Some(presented) = PresentedToken::parse(TokenKind::Agent, token) else {
            return Ok(None);
        };
        let db = self.db();
        let Some(credential) = agent_tokens::credential(db.conn(), presented.selector)? else {
            return Ok(None);
        };
        if !presented.matches(&credential.token_hash) || credential.revoked {
            return Ok(None);
        }
        agent_tokens::touch(db.conn(), presented.selector)?;
        Ok(
            users::by_id(db.conn(), credential.user_id)?.map(|user| AgentSession {
                user,
                token_id: presented.selector.to_owned(),
            }),
        )
    }
}

// Stores a new agent token called `name` for `user_id`.
fn issue_agent_token(tx: &Transaction, user_id: i64, name: &str) -> DirectoryResult<NewAgentToken> {
    let name = label(name);
    if name.is_empty() {
        return Err(DirectoryError::EmptyName);
    }
    let issued = IssuedToken::new(TokenKind::Agent)?;
    agent_tokens::insert(tx, &issued.selector, user_id, &name, &issued.secret_hash)?;
    Ok(NewAgentToken {
        id: issued.selector,
        name,
        token: issued.token,
    })
}
