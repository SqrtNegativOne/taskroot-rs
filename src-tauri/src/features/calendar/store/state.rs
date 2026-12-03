//! Managed store handle shared by every command and the loader.

use tokio::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

use super::model::Store;

/// The managed store lock.
///
/// Uses a read-write lock so concurrent read queries (`query_tasks`,
/// `query_event_instances`, `query_task_dates`, `list_tags`, reminders) run in
/// parallel. Locks are held only for short in-memory reads, validation
/// snapshots, and revision/ETag-guarded commits — never across `CalDAV`
/// network I/O.
pub struct StoreState(pub RwLock<Store>);

impl StoreState {
    #[must_use]
    pub fn new(store: Store) -> Self {
        Self(RwLock::new(store))
    }

    pub async fn read_guard(&self) -> RwLockReadGuard<'_, Store> {
        self.0.read().await
    }

    pub async fn write_guard(&self) -> RwLockWriteGuard<'_, Store> {
        self.0.write().await
    }

    pub async fn read<T>(&self, project: impl FnOnce(&Store) -> T) -> T {
        let guard = self.0.read().await;
        project(&guard)
    }

    pub async fn write<T>(&self, mutate: impl FnOnce(&mut Store) -> T) -> T {
        let mut guard = self.0.write().await;
        mutate(&mut guard)
    }
}
