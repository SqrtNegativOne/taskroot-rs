//! Focus snapshot projection and Tauri-free provider seam for the focus feed.

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use tauri::Manager;

use crate::features::calendar::{AppTask, StoreState};

use super::super::state::{
    current_epoch_millis, StopwatchLabelSource, StopwatchManager, StopwatchPhase, StopwatchState,
};

/// One read of the focus state. `title` is the task's current title when the
/// store still knows the task, so renaming it is reflected without reselecting.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FocusSnapshot {
    pub(super) task_id: Option<String>,
    pub(super) title: Option<String>,
    pub(super) label: Option<String>,
    pub(super) label_source: StopwatchLabelSource,
    pub(super) phase: StopwatchPhase,
    pub(super) active: bool,
    pub(super) tags: Vec<String>,
    pub(super) list: Option<String>,
}

impl FocusSnapshot {
    pub(super) fn from_state(
        state: &StopwatchState,
        task: Option<&AppTask>,
        list: Option<String>,
        now: u64,
    ) -> Self {
        let paused = state.paused_until.is_some_and(|until| until > now);
        let title = task
            .map(|task| task.title.clone())
            .or_else(|| state.label.clone());
        let tags = task
            .and_then(|task| task.tags.as_ref())
            .map_or_else(Vec::new, |tags| {
                tags.iter().map(|tag| tag.name.clone()).collect()
            });
        Self {
            task_id: state.task_id.clone(),
            title,
            label: state.label.clone(),
            label_source: state.label_source,
            phase: state.phase,
            active: state.phase == StopwatchPhase::Running && !paused,
            tags,
            list,
        }
    }
}

/// Snapshot plus timing metadata needed to arm a one-shot pause-expiry timer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct FocusSample {
    pub(super) snapshot: FocusSnapshot,
    pub(super) paused_until: Option<u64>,
    pub(super) now_ms: u64,
}

pub(super) trait SnapshotProvider: Send + Sync + 'static {
    fn read(&self) -> Pin<Box<dyn Future<Output = FocusSample> + Send + '_>>;
}

pub(super) struct AppSnapshotProvider(pub(super) tauri::AppHandle);

impl SnapshotProvider for AppSnapshotProvider {
    fn read(&self) -> Pin<Box<dyn Future<Output = FocusSample> + Send + '_>> {
        let app = self.0.clone();
        Box::pin(async move { current_sample(&app).await })
    }
}

async fn current_sample(app: &tauri::AppHandle) -> FocusSample {
    let state = app
        .try_state::<StopwatchManager>()
        .and_then(|manager| manager.snapshot().ok())
        .unwrap_or_default();
    let now_ms = current_epoch_millis().unwrap_or_default();
    let (task, list) = match app.try_state::<StoreState>() {
        Some(store) => {
            store
                .read(|store| {
                    let task = state
                        .task_id
                        .as_deref()
                        .and_then(|id| store.task(id))
                        .cloned();
                    let list = task
                        .as_ref()
                        .and_then(|task| task.remote_collection_id.as_deref())
                        .and_then(|href| store.calendar(href))
                        .map(|calendar| calendar.display_name.clone());
                    (task, list)
                })
                .await
        }
        None => (None, None),
    };
    let snapshot = FocusSnapshot::from_state(&state, task.as_ref(), list, now_ms);
    FocusSample {
        snapshot,
        paused_until: state.paused_until,
        now_ms,
    }
}
