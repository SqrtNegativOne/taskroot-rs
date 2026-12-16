//! Parallel and progressive collection refresh with startup timing diagnostics.

use std::time::Instant;

use tokio::task::JoinSet;

use super::super::discovery;
use super::super::model::CalendarComponent;
use super::service::{fetch, no_account, AccountService};
use crate::error::AppError;
use crate::features::calendar::store::ops::{self, FetchedCollection};
use crate::features::calendar::{apply, CalDavClient, StoreState};

/// Incremental milestone emitted during a cold startup refresh so windows can
/// populate calendars, tasks, and events as soon as each collection finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshProgress {
    Calendars,
    Collection(CalendarComponent),
}

impl AccountService {
    /// Fetch outside the store lock, guarding against both writes and switches.
    /// # Errors
    /// Returns account, credential, fetch or persistence failures.
    pub async fn refresh(&self, state: &StoreState) -> Result<(), AppError> {
        self.refresh_with_progress(state, |_| {}).await
    }

    /// Fetch every collection concurrently. When `state` is currently empty
    /// (cold startup), each collection is merged into the store as soon as its
    /// `REPORT` returns and `on_progress` fires immediately so the UI populates
    /// progressively. When `state` already holds data (manual Refresh), all
    /// collections are fetched in parallel and swapped atomically under a
    /// `Store::revision()` guard.
    ///
    /// # Errors
    /// Returns account, credential, fetch or persistence failures.
    pub async fn refresh_with_progress<F>(
        &self,
        state: &StoreState,
        on_progress: F,
    ) -> Result<(), AppError>
    where
        F: Fn(RefreshProgress) + Send + Sync,
    {
        let total_start = Instant::now();
        let _guard = self.gate.read().await;
        let gate_ms = total_start.elapsed().as_millis();
        let client_start = Instant::now();
        let mut registry = self.repository.read()?;
        let profile = registry.active().ok_or_else(no_account)?.clone();
        let client = self.cached_or_load_client(&profile)?;
        let client_ms = client_start.elapsed().as_millis();
        crate::perf::log(
            "refresh",
            &format!(
                "begin gate={gate_ms}ms client={client_ms}ms host={} cached_calendars={}",
                profile.account.server_url,
                profile.account.calendars.len()
            ),
        );

        let propfind_start = Instant::now();
        let mut account = profile.account;
        account.calendars =
            discovery::refresh_calendar_list(&client, &account.home_href, &account.calendars)
                .await?;
        let propfind_ms = propfind_start.elapsed().as_millis();

        let (revision, is_cold) = state
            .read(|store| (store.revision(), store.resources.is_empty()))
            .await;

        let fetch_start = Instant::now();
        let resource_count = if is_cold {
            refresh_cold(state, &client, &account.calendars, &on_progress).await?
        } else {
            let fetched = fetch(&client, &account).await?;
            let count: usize = fetched
                .collections
                .iter()
                .map(|collection| collection.resources.len())
                .sum();
            let mut store = state.write_guard().await;
            if store.revision() != revision {
                return Ok(());
            }
            if let Some(active) = registry
                .profiles
                .iter_mut()
                .find(|candidate| candidate.id == profile.id)
            {
                active.account = account;
            }
            self.repository.write(&registry)?;
            apply(&mut store, fetched);
            drop(store);
            log_refresh(
                propfind_ms,
                fetch_start.elapsed().as_millis(),
                total_start.elapsed().as_millis(),
                count,
            );
            return Ok(());
        };

        if let Some(active) = registry
            .profiles
            .iter_mut()
            .find(|candidate| candidate.id == profile.id)
        {
            active.account = account;
        }
        self.repository.write(&registry)?;
        log_refresh(
            propfind_ms,
            fetch_start.elapsed().as_millis(),
            total_start.elapsed().as_millis(),
            resource_count,
        );
        Ok(())
    }

    fn cached_or_load_client(
        &self,
        profile: &super::AccountProfile,
    ) -> Result<CalDavClient, AppError> {
        if let Ok(guard) = self.cached_session.read() {
            if let Some(cached) = guard.as_ref() {
                if cached.id == profile.id {
                    return Ok(cached.client.clone());
                }
            }
        }
        let client = self.profile_client(profile)?;
        if let Ok(mut guard) = self.cached_session.write() {
            *guard = Some(super::service::CachedSession {
                id: profile.id.clone(),
                client: client.clone(),
            });
        }
        Ok(client)
    }
}

async fn refresh_cold<F>(
    state: &StoreState,
    client: &CalDavClient,
    calendars: &[super::super::model::CalendarInfo],
    on_progress: &F,
) -> Result<usize, AppError>
where
    F: Fn(RefreshProgress) + Send + Sync,
{
    state
        .write(|store| {
            store.set_calendars(calendars.to_vec());
        })
        .await;
    on_progress(RefreshProgress::Calendars);

    let mut set = JoinSet::new();
    for calendar in calendars {
        let client = client.clone();
        let href = calendar.href.clone();
        let component = calendar.component;
        set.spawn(async move {
            let start = Instant::now();
            let resources = client.fetch_resources(&href).await?;
            let elapsed_ms = start.elapsed().as_millis();
            Ok::<_, AppError>((component, FetchedCollection { href, resources }, elapsed_ms))
        });
    }

    let mut total_resources: usize = 0;
    while let Some(joined) = set.join_next().await {
        let (component, collection, elapsed_ms) = joined
            .map_err(|error| AppError::Internal(format!("Collection fetch task panicked: {error}")))??;
        let count = collection.resources.len();
        let parse_start = Instant::now();
        state
            .write(|store| {
                ops::apply_collection_resources(store, collection);
            })
            .await;
        let parse_ms = parse_start.elapsed().as_millis();
        crate::perf::log(
            "refresh",
            &format!("collection ({component}): items={count} fetch={elapsed_ms}ms parse={parse_ms}ms"),
        );
        total_resources = total_resources.saturating_add(count);
        on_progress(RefreshProgress::Collection(component));
    }

    Ok(total_resources)
}

fn log_refresh(propfind_ms: u128, fetch_ms: u128, total_ms: u128, resource_count: usize) {
    crate::perf::log(
        "refresh",
        &format!(
            "done propfind={propfind_ms}ms fetch={fetch_ms}ms total={total_ms}ms resources={resource_count}"
        ),
    );
}
