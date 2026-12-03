//! Thin Tauri IPC adapters for the stopwatch feature.
//!
//! State transitions live in `features::stopwatch::state`, work-time crediting
//! and live task-title hydration live in `features::stopwatch::credits`, and
//! flowtime break-expiry scheduling lives in `features::stopwatch::tauri`.

use tauri::Manager;
use tauri_specta::Event;

use crate::error::AppError;
use crate::features::stopwatch::history::{StopwatchHistoryEntry, StopwatchHistoryKind};
use crate::features::stopwatch::{
    credits, notify_focus_feed, reschedule_break_expiry, sync_break_expiry, with_manager,
    StopwatchLabelSource, StopwatchManager, StopwatchState, StopwatchTransition,
};
use crate::ipc::session::{client_for, emit_store_updated, settings_state, store_state};
use crate::ipc_events::{StopwatchUpdated, StoreChangeScope};

// Keep `StopwatchHistoryKind` referenced so bindings keep exporting it via `ipc/mod.rs`.
const _: Option<StopwatchHistoryKind> = None;

pub(crate) fn emit(app: &tauri::AppHandle, state: StopwatchState) {
    let _ = StopwatchUpdated(state).emit(app);
    notify_focus_feed(app);
}

async fn hydrate(app: &tauri::AppHandle, state: StopwatchState) -> StopwatchState {
    let store = store_state(app).ok();
    credits::hydrate_task_title(store.as_deref(), state).await
}

pub(crate) async fn credit_time_spent(
    app: &tauri::AppHandle,
    entries: &[StopwatchHistoryEntry],
) {
    if entries.is_empty() {
        return;
    }
    let state = match store_state(app) {
        Ok(state) => state,
        Err(error) => {
            eprintln!("Cannot credit stopwatch time: {error}");
            return;
        }
    };
    let client = match client_for(app).await {
        Ok(client) => client,
        Err(error) => {
            eprintln!("Cannot credit stopwatch time: {error}");
            return;
        }
    };
    if credits::credit_entries(&state, &client, entries).await {
        emit_store_updated(app, StoreChangeScope::tasks());
    }
}

async fn finish_transition(
    app: &tauri::AppHandle,
    transition: StopwatchTransition,
) -> StopwatchState {
    let hydrated = hydrate(app, transition.state).await;
    if let Ok(settings) = settings_state(app) {
        let clock_style = settings.settings().await.clock_style;
        sync_break_expiry(app, &hydrated, clock_style);
    }
    emit(app, hydrated.clone());
    credit_time_spent(app, &transition.entries).await;
    hydrated
}

pub(crate) async fn flush_and_credit_on_exit(app: &tauri::AppHandle) {
    let Some(manager) = app.try_state::<StopwatchManager>() else {
        return;
    };
    let store = store_state(app).ok();
    let outcome = {
        let client = client_for(app).await.ok();
        credits::flush_and_credit_on_exit(manager.inner(), store.as_deref(), client.as_deref())
            .await
    };
    if let Some((hydrated, credited)) = outcome {
        reschedule_break_expiry(app).await;
        emit(app, hydrated);
        if credited {
            emit_store_updated(app, StoreChangeScope::tasks());
        }
    }
}

/// Flush and clear the outgoing account's stopwatch focus, crediting any
/// accumulated work onto the outgoing account BEFORE it is swapped or cleared.
pub(crate) async fn clear_account_focus(app: &tauri::AppHandle) {
    let Some(manager) = app.try_state::<StopwatchManager>() else {
        return;
    };
    let store = store_state(app).ok();
    let outcome = {
        let client = client_for(app).await.ok();
        credits::clear_account_focus(manager.inner(), store.as_deref(), client.as_deref()).await
    };
    match outcome {
        Ok(Some((cleared, credited))) => {
            reschedule_break_expiry(app).await;
            emit(app, cleared);
            if credited {
                emit_store_updated(app, StoreChangeScope::tasks());
            }
        }
        Ok(None) => {}
        Err(error) => eprintln!("Could not clear the previous account's stopwatch focus: {error}"),
    }
}

/// Re-emit a freshly hydrated `StopwatchUpdated` when a task is edited so
/// windows immediately see renamed titles without running an extra task query.
pub(crate) async fn emit_if_focused_task(app: &tauri::AppHandle, task_id: &str) {
    if let Ok(snapshot) = with_manager(app, StopwatchManager::snapshot) {
        if snapshot.task_id.as_deref() == Some(task_id) {
            emit(app, hydrate(app, snapshot).await);
        }
    }
}

/// Re-emit a hydrated snapshot if a task is currently focused (e.g. after
/// startup load or Refresh populates the store).
pub(crate) async fn emit_hydrated_snapshot(app: &tauri::AppHandle) {
    if let Ok(snapshot) = with_manager(app, StopwatchManager::snapshot) {
        if snapshot.task_id.is_some() {
            emit(app, hydrate(app, snapshot).await);
        }
    }
}

/// # Errors
/// Returns [`AppError::Internal`] when the stopwatch state or system clock is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn get_stopwatch_state(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let snapshot = with_manager(&app, StopwatchManager::snapshot)?;
    Ok(hydrate(&app, snapshot).await)
}

/// Return all persisted stopwatch work and break history entries.
/// # Errors
/// Returns [`AppError::Internal`] or [`AppError::Store`] when history cannot be read.
#[tauri::command]
#[specta::specta]
pub fn get_stopwatch_history(app: tauri::AppHandle) -> Result<Vec<StopwatchHistoryEntry>, AppError> {
    with_manager(&app, StopwatchManager::history)
}

/// Start, pause or resume work.
/// # Errors
/// Returns [`AppError::InvalidInput`] while a break is active.
#[tauri::command]
#[specta::specta]
pub async fn toggle_stopwatch(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let transition = with_manager(&app, StopwatchManager::toggle_work)?;
    Ok(finish_transition(&app, transition).await)
}

/// Start a break from the work done so far (using `flowtime_break_divisor`
/// from `SettingsState`), or cancel an active break.
/// # Errors
/// Returns [`AppError::InvalidInput`] when the session is too short or its break already finished.
#[tauri::command]
#[specta::specta]
pub async fn toggle_break(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let divisor = settings_state(&app)?
        .settings()
        .await
        .flowtime_break_divisor
        .max(1);
    let transition = with_manager(&app, |manager| manager.toggle_break(divisor))?;
    Ok(finish_transition(&app, transition).await)
}

/// Toggle a timed pause using `pause_minutes` from `SettingsState`.
/// # Errors
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn toggle_pause(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let minutes = u64::from(settings_state(&app)?.settings().await.pause_minutes.max(1));
    let transition = with_manager(&app, |manager| manager.toggle_pause(minutes))?;
    Ok(finish_transition(&app, transition).await)
}

/// Extend (`delta_minutes > 0`) or shrink an active timed pause by whole minutes.
/// # Errors
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn adjust_pause(
    app: tauri::AppHandle,
    delta_minutes: i64,
) -> Result<StopwatchState, AppError> {
    let updated = with_manager(&app, |manager| manager.adjust_pause(delta_minutes))?;
    let hydrated = hydrate(&app, updated).await;
    emit(&app, hydrated.clone());
    Ok(hydrated)
}

/// Set or clear the mini tracker label recorded with work and break history.
/// # Errors
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn set_stopwatch_label(
    app: tauri::AppHandle,
    label: Option<String>,
    source: StopwatchLabelSource,
) -> Result<StopwatchState, AppError> {
    let transition = with_manager(&app, |manager| manager.set_label(label, source))?;
    Ok(finish_transition(&app, transition).await)
}

/// Point the stopwatch at a task, or clear the local focus pointer.
/// # Errors
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn set_stopwatch_task(
    app: tauri::AppHandle,
    task_id: Option<String>,
    label: Option<String>,
) -> Result<StopwatchState, AppError> {
    let transition = with_manager(&app, |manager| manager.set_task(task_id, label))?;
    Ok(finish_transition(&app, transition).await)
}

/// Atomically focus `task_id` and start work if paused or stopped.
/// # Errors
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn start_focus_task(
    app: tauri::AppHandle,
    task_id: String,
) -> Result<StopwatchState, AppError> {
    let label = match store_state(&app) {
        Ok(store) => store.read(|s| s.task(&task_id).map(|t| t.title.clone())).await,
        Err(_) => None,
    };
    let transition = with_manager(&app, |manager| manager.start_focus_task(task_id, label))?;
    Ok(finish_transition(&app, transition).await)
}

/// Atomically pause any running work (clearing timed pauses) and clear focus.
/// # Errors
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn stop_focus(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let transition = with_manager(&app, StopwatchManager::stop_focus)?;
    Ok(finish_transition(&app, transition).await)
}

/// # Errors
/// Returns [`AppError::Internal`] when the stopwatch state is unavailable.
#[tauri::command]
#[specta::specta]
pub async fn reset_stopwatch(app: tauri::AppHandle) -> Result<StopwatchState, AppError> {
    let transition = with_manager(&app, StopwatchManager::reset)?;
    Ok(finish_transition(&app, transition).await)
}
