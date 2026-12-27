// A `SyncTransport` calling a server vault in process, for tests and the sync simulator
// (docs/05 §5); the same calls the server's routes make.

use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::notes::actor::{Actor, ActorKind};
use crate::notes::path::VaultPath;
use crate::store::hash::RevHash;
use crate::sync::client::{RemoteError, SyncTransport};
use crate::sync::effects::Base;
use crate::sync::protocol::{Manifest, Pushed, RemoteFile};
use crate::vault::Vault;

pub struct DirectTransport<'a> {
    server: &'a Mutex<Vault>,
    // Whose device syncs, as the server's routes record it.
    actor: Actor,
}

impl<'a> DirectTransport<'a> {
    pub fn new(server: &'a Mutex<Vault>, user: &str) -> Self {
        Self {
            server,
            actor: Actor::new(user, ActorKind::Sync),
        }
    }

    fn server(&self) -> MutexGuard<'a, Vault> {
        self.server.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SyncTransport for DirectTransport<'_> {
    fn manifest(
        &self,
        since: i64,
        epoch: Option<&str>,
        newest: &[Base],
    ) -> Result<Manifest, RemoteError> {
        Ok(self.server().sync_manifest_after(since, epoch, newest)?)
    }

    fn get_file(&self, path: &VaultPath) -> Result<RemoteFile, RemoteError> {
        Ok(self.server().sync_file(path)?)
    }

    fn put_file(
        &self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
    ) -> Result<Pushed, RemoteError> {
        Ok(self.server().sync_push(path, bytes, base, &self.actor)?)
    }

    fn delete_file(&self, path: &VaultPath, base: &RevHash) -> Result<Pushed, RemoteError> {
        Ok(self.server().sync_delete(path, base, &self.actor)?)
    }

    fn move_file(&self, from: &VaultPath, to: &VaultPath) -> Result<Pushed, RemoteError> {
        Ok(self.server().sync_move(from, to, &self.actor)?)
    }
}
