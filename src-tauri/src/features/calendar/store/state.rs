//! Managed store handle shared by every command and the loader.

use std::sync::{Mutex as StdMutex, RwLock as StdRwLock};

use serde::{Deserialize, Serialize};
use specta::Type;
use tokio::sync::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use super::super::history::{HistoryEntry, UndoHistory, UndoState};
use super::model::Store;

/// Lifecycle phase of the initial/manual `CalDAV` load for UI loading states.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StoreLoadStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Error {
        message: String,
    },
}

/// The managed store lock.
///
/// Uses a read-write lock so concurrent read queries (`query_tasks`,
/// `query_event_instances`, `query_task_dates`, `list_tags`, reminders) run in
/// parallel. Locks are held only for short in-memory reads, validation
/// snapshots, and revision/ETag-guarded commits — never across `CalDAV`
/// network I/O.
///
/// A separate `write_lock` serializes outbound `CalDAV` mutations so rapid
/// local edits never race against each other's `ETag`s or against an in-flight
/// create, while keeping all read queries completely unblocked.
pub struct StoreState {
    store: RwLock<Store>,
    write_lock: Mutex<()>,
    load_status: StdRwLock<StoreLoadStatus>,
    history: StdMutex<UndoHistory>,
}

impl StoreState {
    #[must_use]
    pub fn new(store: Store) -> Self {
        Self {
            store: RwLock::new(store),
            write_lock: Mutex::new(()),
            load_status: StdRwLock::new(StoreLoadStatus::Idle),
            history: StdMutex::new(UndoHistory::default()),
        }
    }

    pub async fn read_guard(&self) -> RwLockReadGuard<'_, Store> {
        self.store.read().await
    }

    pub async fn write_guard(&self) -> RwLockWriteGuard<'_, Store> {
        self.store.write().await
    }

    pub async fn read<T>(&self, project: impl FnOnce(&Store) -> T) -> T {
        let guard = self.store.read().await;
        project(&guard)
    }

    pub async fn write<T>(&self, mutate: impl FnOnce(&mut Store) -> T) -> T {
        let mut guard = self.store.write().await;
        mutate(&mut guard)
    }

    /// Acquire the global mutation lock without blocking concurrent readers.
    pub async fn lock_writes(&self) -> MutexGuard<'_, ()> {
        self.write_lock.lock().await
    }

    #[must_use]
    pub fn load_status(&self) -> StoreLoadStatus {
        self.load_status
            .read()
            .map_or(StoreLoadStatus::Idle, |guard| guard.clone())
    }

    pub fn set_load_status(&self, status: StoreLoadStatus) {
        if let Ok(mut guard) = self.load_status.write() {
            *guard = status;
        }
    }

    pub fn record_history(&self, entry: HistoryEntry) {
        if let Ok(mut guard) = self.history.lock() {
            guard.push(entry);
        }
    }

    #[must_use]
    pub fn undo_state(&self) -> UndoState {
        self.history
            .lock()
            .map_or_else(|_| UndoState::default(), |guard| guard.state())
    }

    pub fn clear_history(&self) {
        if let Ok(mut guard) = self.history.lock() {
            guard.clear();
        }
    }

    pub fn prune_history_collection(&self, collection_href: &str) {
        if let Ok(mut guard) = self.history.lock() {
            guard.prune_collection(collection_href);
        }
    }

    pub(crate) fn with_history<T>(&self, f: impl FnOnce(&mut UndoHistory) -> T) -> T {
        match self.history.lock() {
            Ok(mut guard) => f(&mut guard),
            Err(poisoned) => {
                let mut guard = poisoned.into_inner();
                f(&mut guard)
            }
        }
    }
}
