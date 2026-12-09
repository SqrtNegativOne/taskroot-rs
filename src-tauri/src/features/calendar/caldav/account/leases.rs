//! Leases pin account identity throughout a store operation, including reminders.

use std::ops::Deref;

use tokio::sync::OwnedRwLockReadGuard;

use super::service::{AccountService, CachedSession};
use crate::error::AppError;
use crate::features::calendar::CalDavClient;

pub struct AccountScope {
    pub id: String,
    _guard: OwnedRwLockReadGuard<()>,
}

/// Keep this lease alive through the entire store/network operation.
/// A switch cannot commit while a command still uses the previous client.
pub struct ClientLease {
    client: CalDavClient,
    _scope: AccountScope,
}

impl ClientLease {
    /// Release the account gate and return the leased client for one-shot
    /// headless sessions that manage their own lifecycle.
    #[must_use]
    pub fn into_client(self) -> CalDavClient {
        self.client
    }
}

impl Deref for ClientLease {
    type Target = CalDavClient;
    fn deref(&self) -> &Self::Target {
        &self.client
    }
}

impl AccountService {
    /// Pin the active identity without querying credentials or contacting a server.
    /// # Errors
    /// Returns missing-account or registry storage failures.
    pub async fn scope(&self) -> Result<AccountScope, AppError> {
        let guard = self.gate.clone().read_owned().await;
        if let Ok(cache) = self.cached_session.read() {
            if let Some(cached) = cache.as_ref() {
                return Ok(AccountScope {
                    id: cached.id.clone(),
                    _guard: guard,
                });
            }
        }
        let registry = self.repository.read()?;
        let id = registry
            .active_id
            .ok_or_else(|| AppError::Auth("No CalDAV account is active".to_string()))?;
        Ok(AccountScope { id, _guard: guard })
    }

    /// Return a leased [`CalDavClient`], reusing the in-memory cached client
    /// when available so steady-state mutations never re-read `account.json`
    /// or query the OS keychain.
    ///
    /// # Errors
    /// Returns missing-account, credential or URL failures.
    pub async fn client(&self) -> Result<ClientLease, AppError> {
        let guard = self.gate.clone().read_owned().await;
        if let Ok(cache) = self.cached_session.read() {
            if let Some(cached) = cache.as_ref() {
                return Ok(ClientLease {
                    client: cached.client.clone(),
                    _scope: AccountScope {
                        id: cached.id.clone(),
                        _guard: guard,
                    },
                });
            }
        }

        let registry = self.repository.read()?;
        let id = registry
            .active_id
            .clone()
            .ok_or_else(|| AppError::Auth("No CalDAV account is active".to_string()))?;
        let profile = registry.profile(&id)?;
        let client = self.profile_client(profile)?;
        if let Ok(mut cache) = self.cached_session.write() {
            *cache = Some(CachedSession {
                id: id.clone(),
                client: client.clone(),
            });
        }
        Ok(ClientLease {
            client,
            _scope: AccountScope { id, _guard: guard },
        })
    }
}
