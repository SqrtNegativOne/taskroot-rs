//! Session-scoped lossless Undo/Redo stack backed by raw `.ics` resource deltas
//! and calendar metadata changes.

mod apply;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;

pub use apply::{redo, undo, UndoTarget};

const MAX_HISTORY_ENTRIES: usize = 50;
const COALESCE_WINDOW: Duration = Duration::from_secs(3);

/// Public snapshot of undo/redo availability for the UI.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UndoState {
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
}

/// Result returned when an undo or redo step completes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UndoOutcome {
    pub label: String,
    pub tasks: bool,
    pub events: bool,
    pub calendars: bool,
}

/// One reversible mutation recorded against a CalDAV resource or collection.
#[derive(Debug, Clone)]
pub enum HistoryChange {
    ResourceCreate {
        href: String,
        collection: String,
        after_raw: String,
        expected_etag: Option<String>,
    },
    ResourceUpdate {
        href: String,
        collection: String,
        before_raw: String,
        after_raw: String,
        expected_etag: Option<String>,
    },
    ResourceDelete {
        href: String,
        collection: String,
        before_raw: String,
        expected_etag: Option<String>,
    },
    ResourceMove {
        old_href: String,
        old_collection: String,
        new_href: String,
        new_collection: String,
        before_raw: String,
        after_raw: String,
        expected_etag: Option<String>,
    },
    CalendarRename {
        href: String,
        before_name: String,
        after_name: String,
    },
    CalendarColor {
        href: String,
        before_color: Option<String>,
        after_color: Option<String>,
    },
}

impl HistoryChange {
    #[must_use]
    pub fn scope(&self) -> (bool, bool, bool) {
        match self {
            Self::ResourceCreate { after_raw, .. } => raw_scope(after_raw),
            Self::ResourceUpdate { before_raw, after_raw, .. }
            | Self::ResourceMove { before_raw, after_raw, .. } => {
                let (t1, e1, _) = raw_scope(before_raw);
                let (t2, e2, _) = raw_scope(after_raw);
                (t1 || t2, e1 || e2, false)
            }
            Self::ResourceDelete { before_raw, .. } => raw_scope(before_raw),
            Self::CalendarRename { .. } | Self::CalendarColor { .. } => (false, false, true),
        }
    }

    #[must_use]
    pub fn references_collection(&self, collection_href: &str) -> bool {
        match self {
            Self::ResourceCreate { collection, .. }
            | Self::ResourceUpdate { collection, .. }
            | Self::ResourceDelete { collection, .. } => collection == collection_href,
            Self::ResourceMove {
                old_collection,
                new_collection,
                ..
            } => old_collection == collection_href || new_collection == collection_href,
            Self::CalendarRename { href, .. } | Self::CalendarColor { href, .. } => {
                href == collection_href
            }
        }
    }
}

fn raw_scope(raw: &str) -> (bool, bool, bool) {
    let tasks = raw.contains("BEGIN:VTODO");
    let events = raw.contains("BEGIN:VEVENT");
    (tasks, events, false)
}

/// One user-visible undoable step (may bundle multiple resource changes, such
/// as `rename_tag` or `convert_event_to_task`).
#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub label: String,
    pub changes: Vec<HistoryChange>,
    pub coalesce_key: Option<String>,
    pub recorded_at: Instant,
}

impl HistoryEntry {
    #[must_use]
    pub fn new(label: impl Into<String>, changes: Vec<HistoryChange>) -> Self {
        Self {
            label: label.into(),
            changes,
            coalesce_key: None,
            recorded_at: Instant::now(),
        }
    }

    #[must_use]
    pub fn with_coalesce_key(mut self, key: impl Into<String>) -> Self {
        self.coalesce_key = Some(key.into());
        self
    }

    #[must_use]
    pub fn scope(&self) -> (bool, bool, bool) {
        self.changes.iter().fold((false, false, false), |(t, e, c), change| {
            let (ct, ce, cc) = change.scope();
            (t || ct, e || ce, c || cc)
        })
    }

    fn references_collection(&self, collection_href: &str) -> bool {
        self.changes
            .iter()
            .any(|change| change.references_collection(collection_href))
    }
}

/// Bounded in-memory undo/redo stack for the active CalDAV session.
#[derive(Default)]
pub struct UndoHistory {
    undo: VecDeque<HistoryEntry>,
    redo: VecDeque<HistoryEntry>,
    /// Last ETag produced by a recorded mutation or undo/redo per resource href.
    /// Comparing the live store ETag against this map lets multi-step undo/redo
    /// chains advance ETags seamlessly while still rejecting external or
    /// unrecorded edits with `Conflict`.
    known_etags: HashMap<String, Option<String>>,
}

impl UndoHistory {
    pub fn push(&mut self, entry: HistoryEntry) {
        if entry.changes.is_empty() {
            return;
        }
        self.redo.clear();
        self.record_known_etags(&entry.changes);
        if self.try_coalesce(&entry) {
            return;
        }
        self.undo.push_back(entry);
        while self.undo.len() > MAX_HISTORY_ENTRIES {
            self.undo.pop_front();
        }
    }

    fn record_known_etags(&mut self, changes: &[HistoryChange]) {
        for change in changes {
            match change {
                HistoryChange::ResourceCreate {
                    href,
                    expected_etag,
                    ..
                }
                | HistoryChange::ResourceUpdate {
                    href,
                    expected_etag,
                    ..
                } => {
                    self.known_etags.insert(href.clone(), expected_etag.clone());
                }
                HistoryChange::ResourceDelete { href, .. } => {
                    self.known_etags.remove(href);
                }
                HistoryChange::ResourceMove {
                    old_href,
                    new_href,
                    expected_etag,
                    ..
                } => {
                    self.known_etags.remove(old_href);
                    self.known_etags
                        .insert(new_href.clone(), expected_etag.clone());
                }
                HistoryChange::CalendarRename { .. } | HistoryChange::CalendarColor { .. } => {}
            }
        }
    }

    pub(super) fn expected_etag(&self, href: &str) -> Option<&str> {
        self.known_etags.get(href).and_then(|etag| etag.as_deref())
    }

    pub(super) fn set_known_etag(&mut self, href: String, etag: Option<String>) {
        self.known_etags.insert(href, etag);
    }

    pub(super) fn remove_known_etag(&mut self, href: &str) {
        self.known_etags.remove(href);
    }

    fn try_coalesce(&mut self, incoming: &HistoryEntry) -> bool {
        let Some(key) = incoming.coalesce_key.as_deref() else {
            return false;
        };
        let Some(previous) = self.undo.back_mut() else {
            return false;
        };
        if previous.coalesce_key.as_deref() != Some(key) {
            return false;
        }
        if incoming
            .recorded_at
            .saturating_duration_since(previous.recorded_at)
            > COALESCE_WINDOW
        {
            return false;
        }
        let (
            [HistoryChange::ResourceUpdate {
                href: prev_href,
                after_raw: prev_after,
                expected_etag: prev_etag,
                ..
            }],
            [HistoryChange::ResourceUpdate {
                href: next_href,
                after_raw: next_after,
                expected_etag: next_etag,
                ..
            }],
        ) = (previous.changes.as_mut_slice(), incoming.changes.as_slice())
        else {
            return false;
        };
        if prev_href != next_href {
            return false;
        }
        prev_after.clone_from(next_after);
        prev_etag.clone_from(next_etag);
        previous.label.clone_from(&incoming.label);
        previous.recorded_at = incoming.recorded_at;
        true
    }

    #[must_use]
    pub fn state(&self) -> UndoState {
        UndoState {
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
            undo_label: self.undo.back().map(|entry| entry.label.clone()),
            redo_label: self.redo.back().map(|entry| entry.label.clone()),
        }
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.known_etags.clear();
    }

    pub fn prune_collection(&mut self, collection_href: &str) {
        self.undo
            .retain(|entry| !entry.references_collection(collection_href));
        self.redo
            .retain(|entry| !entry.references_collection(collection_href));
    }

    pub(super) fn pop_undo(&mut self) -> Option<HistoryEntry> {
        self.undo.pop_back()
    }

    pub(super) fn pop_redo(&mut self) -> Option<HistoryEntry> {
        self.redo.pop_back()
    }

    pub(super) fn push_undo_raw(&mut self, entry: HistoryEntry) {
        self.undo.push_back(entry);
        while self.undo.len() > MAX_HISTORY_ENTRIES {
            self.undo.pop_front();
        }
    }

    pub(super) fn push_redo_raw(&mut self, entry: HistoryEntry) {
        self.redo.push_back(entry);
        while self.redo.len() > MAX_HISTORY_ENTRIES {
            self.redo.pop_front();
        }
    }
}
